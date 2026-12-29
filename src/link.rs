//! Getting connected to a laser: finding out what is in the way, saying it plainly, and putting it right.
//! - USB on Linux: only some users may use a USB serial port. `allow` installs the rule that lets the person at
//!   this computer use lasers, after Linux's own password window (pkexec). No terminal, no logging out.
//! - Network: `why_no_answer` looks at both addresses and the cable. `find` looks for the laser everywhere it can
//!   be: on the home network, and at the other end of a cable from each network socket, with an address of its own
//!   for this computer where the laser needs one (`open_way`).

use std::net::Ipv4Addr;

/// What is in the way of a connection, and what to do about it. Shown in a window that stays (`crate::linkui`).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Trouble {
    /// What is wrong, in a sentence.
    pub what: String,
    /// What to do about it.
    pub todo: Vec<String>,
    /// What LaserCraft can do about it.
    pub fixes: Vec<Fix>,
    /// A command that does the same by hand.
    pub by_hand: Option<String>,
    /// For someone who helps: what was tried, and what came back.
    pub details: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Fix {
    /// Let this user use USB lasers (the serial port that was refused, or empty).
    Allow(String),
    /// Look for the laser on every network this computer has, setting up its sockets where that's needed.
    Find,
}

impl Trouble {
    /// All of it as text, for the clipboard.
    pub fn text(&self) -> String {
        let mut s = format!("{}\n", self.what);
        for t in &self.todo {
            s += &format!("- {t}\n");
        }
        if let Some(c) = &self.by_hand {
            s += &format!("By hand: {c}\n");
        }
        s + &format!("\nLaserCraft {}: {}\n", env!("CARGO_PKG_VERSION"), self.details)
    }
}

/// Is this error Linux refusing the USB port?
pub fn refused(e: &str) -> bool {
    let l = e.to_lowercase();
    cfg!(target_os = "linux") && (l.contains("permission denied") || l.contains("os error 13"))
}

/// A USB laser Linux doesn't let this user have. `port`: its serial port, or empty for a K40 or galvo board.
pub fn usb_refused(port: &str, e: &str) -> Trouble {
    Trouble {
        what: "The laser is plugged in, but Linux doesn't allow LaserCraft to use it yet.".into(),
        todo: vec![
            "Linux keeps USB devices like this one closed until the computer's owner says yes. That is needed once, not every time.".into(),
            "Press the button below and type the password you use to log in to this computer. LaserCraft then connects by itself.".into(),
            "The password goes to Linux, not to LaserCraft. Linux's window may call this program “/usr/bin/sh”.".into(),
        ],
        fixes: vec![Fix::Allow(port.into())],
        by_hand: (!port.is_empty()).then(|| "sudo usermod -aG dialout $USER".into()),
        details: format!("USB {}: {e}", if port.is_empty() { "laser" } else { port }),
    }
}

/// One of this computer's addresses.
#[derive(Clone, Debug, PartialEq)]
pub struct Net {
    pub name: String,
    pub ip: Ipv4Addr,
    pub mask: Ipv4Addr,
}

impl Net {
    fn reaches(&self, ip: Ipv4Addr) -> bool {
        let m = u32::from(self.mask);
        // (an address that is a network of its own reaches what is numbered next to it: that's our own cable)
        let m = if m == u32::MAX { 0xFFFF_FF00 } else { m };
        u32::from(self.ip) & m == u32::from(ip) & m
    }
}

/// A network socket of this computer (Linux only).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Socket {
    pub name: String,
    /// There is a live device at the other end of its cable.
    pub plugged: bool,
    /// Nothing is lost by using it for the laser: the internet doesn't come in through it alone.
    pub free: bool,
    /// Mbit/s, when there is a signal.
    pub speed: Option<u32>,
    /// A chip that is known to miss slow devices (Intel I225 / I226).
    pub fussy: bool,
}

/// What the computer's side looks like.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Look {
    pub nets: Vec<Net>,
    pub sockets: Vec<Socket>,
    /// Something is switched on at the laser's address (`None`: can't tell).
    pub seen: Option<bool>,
}

/// The first three numbers of an address, with a dot.
fn start(ip: Ipv4Addr) -> String {
    let [a, b, c, _] = ip.octets();
    format!("{a}.{b}.{c}.")
}

/// Why the laser doesn't answer at this address.
pub fn why_no_answer(laser: Ipv4Addr, look: &Look, details: String) -> Trouble {
    let find = "Press “Find My Laser”: LaserCraft looks for it on your home network and on a cable straight from this computer, and sets this computer up for it.".to_string();
    let t = |what: String, mut todo: Vec<String>| {
        todo.insert(0, find.clone());
        Trouble { what, todo, fixes: vec![Fix::Find], by_hand: None, details: details.clone() }
    };
    if look.nets.iter().any(|n| n.ip == laser) {
        return t(
            format!("{laser} is this computer's own address, so LaserCraft was calling this computer instead of the laser."),
            vec!["The laser and the computer each need their own address: the first three numbers the same, the last one different. Like two houses in the same street.".into(), "The address to type here is the one on the laser's own screen.".into()],
        );
    }
    if !look.nets.iter().any(|n| n.reaches(laser)) {
        // where the computer is, without the addresses a socket gives itself when nobody answers
        let what = match look.nets.iter().find(|n| !n.ip.is_link_local()) {
            Some(n) => format!("The laser and this computer aren't on the same network yet. The laser's address starts with {}, this computer's with {}", start(laser), start(n.ip)),
            None => "This computer isn't connected to a network yet, so it can't reach the laser.".into(),
        };
        return t(what, no_signal(look));
    }
    if look.seen == Some(true) {
        return t(
            format!("Something is switched on at {laser}, but it didn't answer like a Ruida laser."),
            vec!["Is LightBurn or RDWorks open, here or on another computer? Close it: the laser talks to one program at a time.".into(), "Another device may have the same address. Compare it with the laser's own screen.".into()],
        );
    }
    let mut todo = no_signal(look);
    todo.push(format!("Is the laser on? Compare all four numbers with the laser's own screen: here it says {laser}."));
    t(format!("Nothing answered at {laser}."), todo)
}

/// What to do about network sockets without a signal, when a cable may be in one.
fn no_signal(look: &Look) -> Vec<String> {
    let dark: Vec<&Socket> = look.sockets.iter().filter(|s| !s.plugged).collect();
    let mut todo = Vec::new();
    if dark.is_empty() {
        return todo;
    }
    todo.push(match look.sockets.len() {
        1 => "This computer's network socket gets no signal. If the laser's cable is in it: switch the laser on, push both ends in until they click, and try another cable.".to_string(),
        n => format!("{} of this computer's {n} network sockets get no signal. If the laser's cable is in such a one (no small lights next to it): switch the laser on, push both ends in until they click, and try another cable or the other socket.", dark.len()),
    });
    if dark.iter().any(|s| s.fussy) {
        todo.push("The network chip in this computer (Intel I225 / I226) sometimes doesn't see slow devices like a laser. Plugging the laser into your internet box (router), or a small network switch between the two, gets around that.".into());
    }
    todo
}

/// The parts of the usual home networks where a laser can be: the typed address first, then the ones lasers and
/// routers come with.
pub fn places(typed: Option<Ipv4Addr>) -> Vec<[u8; 3]> {
    let mut v: Vec<[u8; 3]> = Vec::new();
    let typed = typed.filter(|t| t.is_private()).map(|t| [t.octets()[0], t.octets()[1], t.octets()[2]]);
    for p in typed.into_iter().chain([[192, 168, 1], [192, 168, 0], [192, 168, 2], [10, 0, 0]]) {
        if !v.contains(&p) {
            v.push(p);
        }
    }
    v
}

/// Nothing found: what was tried, what was seen, and what is left to do. `there`: devices that answered on a cable
/// from a free socket, but not like a Ruida.
pub fn not_found(typed: Option<Ipv4Addr>, look: &Look, there: &[(String, Ipv4Addr)], firewall: bool, log: &[String]) -> Trouble {
    let dark = look.sockets.iter().any(|s| !s.plugged);
    let cable = look.sockets.iter().any(|s| s.plugged && s.free);
    let mut todo = Vec::new();
    let what = if let Some((_, ip)) = there.first() {
        todo.push("Is LightBurn or RDWorks open, here or on another computer? Close it: the laser talks to one program at a time.".to_string());
        todo.push("Switch the laser off, wait a few seconds, and switch it on again. Then press “Find My Laser” once more.".into());
        format!("The cable works, and something answers at {ip}, but not like a Ruida laser.")
    } else if cable {
        "There is a signal on the cable, but no Ruida laser answered.".into()
    } else if dark && look.nets.is_empty() {
        "This computer's network socket gets no signal from the cable.".into()
    } else {
        "No Ruida laser answered on your network.".into()
    };
    todo.extend(no_signal(look));
    let tried: Vec<String> = places(typed).iter().map(|p| format!("{}.{}.{}.", p[0], p[1], p[2])).collect();
    todo.push(format!("Look at the address on the laser's own screen (often under Menu, then IP). LaserCraft tried every address that starts with {} Does the laser's start differently? Type it here and press “Find My Laser” again.", tried.join(" or ")));
    if firewall {
        todo.push("This computer's firewall is on, and it may hold back the laser's answers. The line below lets them through.".into());
    }
    todo.push("USB works in the meantime: choose USB cable in the Laser panel.".into());
    Trouble { what, todo, fixes: vec![Fix::Find], by_hand: firewall.then(|| format!("sudo ufw allow proto udp to any port {}", crate::ruida::PORT_FROM_LASER)), details: log.join("; ") }
}

/// A free address for this computer next to the laser's.
fn next_to(laser: Ipv4Addr, taken: &[Ipv4Addr]) -> Ipv4Addr {
    let [a, b, c, d] = laser.octets();
    [237u8, 236, 235, 231, 229, 227, 223, 217, 187, 173, 157, 53].iter().filter(|x| **x != d).map(|x| Ipv4Addr::new(a, b, c, *x)).find(|ip| !taken.contains(ip)).unwrap_or(Ipv4Addr::new(a, b, c, if d == 239 { 238 } else { 239 }))
}

/// A Ruida found on the network.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub ip: Ipv4Addr,
    /// The network socket that was set up to reach it, or empty.
    pub socket: String,
}

/// What came of looking for lasers: some, or why not.
pub type Search = Result<Vec<Found>, Trouble>;

/// Why the USB permission wasn't given.
#[derive(Clone, Debug, PartialEq)]
pub enum No {
    /// The password window was closed.
    Cancelled,
    /// The password was wrong, or there is no password window on this system.
    Refused,
    Failed(String),
}

#[cfg(not(target_arch = "wasm32"))]
pub use live::*;

#[cfg(not(target_arch = "wasm32"))]
mod live {
    use super::*;
    use crate::ruida::{PORT_FROM_LASER, PORT_TO_LASER};
    use std::collections::BTreeSet;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    /// The rule that opens USB lasers to the person at this computer (also in the .deb and .rpm).
    const RULES: &str = include_str!("../packaging/linux/70-lasercraft-k40.rules");
    /// What runs after the password was given. $1: the rule, $2: the serial port that was refused (or nothing).
    /// The rule works at once and stays; where a system doesn't follow it, this port is opened directly and the
    /// user joins the group that may use serial ports.
    pub(super) const ALLOW: &str = r#"set -e
file="${LASERCRAFT_RULES:-/etc/udev/rules.d}/70-lasercraft.rules"
mkdir -p "${file%/*}"
printf '%s\n' "$1" > "$file"
chmod 644 "$file"
udevadm control --reload || true
udevadm trigger --action=change --subsystem-match=tty --subsystem-match=usb || true
udevadm settle --timeout=5 || true
user=$(id -un "$PKEXEC_UID")
case "$2" in
/dev/ttyUSB[0-9]*|/dev/ttyACM[0-9]*)
  if ! getfacl -p "$2" 2>/dev/null | grep -q "^user:$user:rw"; then
    setfacl -m "u:$user:rw" "$2" 2>/dev/null || chown "$user" "$2"
    group=$(stat -c %G "$2")
    case "$group" in dialout|uucp) usermod -aG "$group" "$user" || true;; esac
  fi;;
esac
"#;
    /// The network settings LaserCraft makes for a cable straight to the laser.
    const CABLE: &str = "LaserCraft laser";

    /// Ask for the password, then let this user use USB lasers. Waits until that's done.
    pub fn allow(port: &str) -> Result<(), No> {
        let out = Command::new("pkexec").args(["/bin/sh", "-c", ALLOW, "lasercraft", RULES, port]).stdin(Stdio::null()).output();
        let out = match out {
            Ok(o) => o,
            Err(_) => return Err(No::Refused),
        };
        match out.status.code() {
            Some(0) => {}
            Some(126) => return Err(No::Cancelled),
            Some(127) => return Err(No::Refused),
            _ => return Err(No::Failed(String::from_utf8_lossy(&out.stderr).trim().lines().last().unwrap_or("no reason given").to_string())),
        }
        let until = Instant::now() + Duration::from_secs(3);
        while !port.is_empty() && !may_use(port) {
            if Instant::now() > until {
                return Err(No::Failed(format!("{port} is still closed")));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Ok(())
    }

    #[cfg(unix)]
    pub(super) fn may_use(port: &str) -> bool {
        let Ok(p) = std::ffi::CString::new(port) else { return false };
        // SAFETY: a valid, ended string
        unsafe { libc::access(p.as_ptr(), libc::R_OK | libc::W_OK) == 0 }
    }
    #[cfg(not(unix))]
    pub(super) fn may_use(_port: &str) -> bool {
        true
    }

    /// This computer's addresses, without the ones programs make for themselves.
    pub fn nets() -> Vec<Net> {
        let made_up = ["docker", "br-", "virbr", "vmnet", "vboxnet", "veth", "tun", "tap", "wg", "tailscale", "zt"];
        if_addrs::get_if_addrs()
            .unwrap_or_default()
            .into_iter()
            .filter(|i| !i.is_loopback() && !made_up.iter().any(|m| i.name.starts_with(m)))
            .filter_map(|i| match i.addr {
                if_addrs::IfAddr::V4(a) => Some(Net { name: i.name, ip: a.ip, mask: a.netmask }),
                _ => None,
            })
            .collect()
    }

    /// The names of the networks the internet comes in through (/proc/net/route).
    pub(super) fn internet(route: &str) -> BTreeSet<String> {
        route.lines().skip(1).filter_map(|l| {
            let mut w = l.split_whitespace();
            let (name, to) = (w.next()?, w.next()?);
            (to == "00000000").then(|| name.to_string())
        }).collect()
    }

    /// This computer's network sockets (Linux).
    pub fn sockets() -> Vec<Socket> {
        let read = |p: String| std::fs::read_to_string(p).unwrap_or_default().trim().to_string();
        let net = internet(&read("/proc/net/route".into()));
        // (for trying this out on a computer without a real socket)
        let any = std::env::var_os("LASERCRAFT_ANY_SOCKET").is_some();
        let Ok(dir) = std::fs::read_dir("/sys/class/net") else { return Vec::new() };
        let mut v: Vec<Socket> = dir
            .flatten()
            .filter_map(|e| {
                let (name, p) = (e.file_name().to_string_lossy().to_string(), e.path());
                let real = (p.join("device").exists() || any) && !p.join("wireless").exists() && !p.join("phy80211").exists();
                if !real || read(format!("{}/type", p.display())) != "1" {
                    return None;
                }
                Some(Socket { plugged: read(format!("{}/carrier", p.display())) == "1", free: !net.contains(&name) || net.len() > 1, speed: read(format!("{}/speed", p.display())).parse().ok().filter(|s| *s < 1_000_000), fussy: std::fs::read_link(p.join("device/driver")).is_ok_and(|d| d.ends_with("igc")), name })
            })
            .collect();
        v.sort_by(|a, b| a.name.cmp(&b.name));
        v
    }

    /// Is something switched on at this address? From what the computer heard when it called it (/proc/net/arp).
    pub(super) fn heard(arp: &str, ip: Ipv4Addr) -> Option<bool> {
        let ip = ip.to_string();
        let mut seen = None;
        for l in arp.lines().skip(1) {
            let w: Vec<&str> = l.split_whitespace().collect();
            if w.len() >= 6 && w[0] == ip {
                seen = Some(seen == Some(true) || (w[2] != "0x0" && w[3] != "00:00:00:00:00:00"));
            }
        }
        seen
    }

    /// Look at the computer's side, after calling the laser.
    pub fn look(laser: Ipv4Addr) -> Look {
        let arp = std::fs::read_to_string("/proc/net/arp").ok();
        Look { nets: nets(), sockets: sockets(), seen: arp.and_then(|a| heard(&a, laser)) }
    }

    /// The computer's side in a line, for the details.
    pub fn in_words(l: &Look) -> String {
        let nets: Vec<String> = l.nets.iter().map(|n| format!("{} {}/{}", n.name, n.ip, u32::from(n.mask).count_ones())).collect();
        let sockets: Vec<String> = l.sockets.iter().map(|s| format!("{} {}{}", s.name, match (s.plugged, s.speed) { (true, Some(v)) => format!("{v} Mbit/s"), (true, None) => "signal".into(), _ => "no signal".into() }, if s.free { "" } else { ", carries the internet" })).collect();
        format!("this computer: {}; sockets: {}; heard at that address: {}", if nets.is_empty() { "no address".into() } else { nets.join(", ") }, if sockets.is_empty() { "unknown".into() } else { sockets.join(", ") }, match l.seen { Some(true) => "something", Some(false) => "nothing", None => "not known" })
    }

    /// Send only through this network socket, whatever the computer's other networks are.
    pub fn through(s: &std::net::UdpSocket, socket: &str) -> bool {
        #[cfg(target_os = "linux")]
        {
            use std::os::fd::AsRawFd;
            // SAFETY: the name and its length belong together, and the socket is open
            unsafe { libc::setsockopt(s.as_raw_fd(), libc::SOL_SOCKET, libc::SO_BINDTODEVICE, socket.as_ptr().cast(), socket.len() as libc::socklen_t) == 0 }
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (s, socket);
            false
        }
    }

    /// Ask these addresses whether they are a Ruida, and stop at the first that is. `from`: this computer's
    /// address and network socket to ask from, or the usual way.
    fn ask(them: &[Ipv4Addr], from: Option<(Ipv4Addr, &str)>) -> Result<Vec<Ipv4Addr>, String> {
        let s = std::net::UdpSocket::bind((from.map_or(Ipv4Addr::UNSPECIFIED, |f| f.0), PORT_FROM_LASER)).map_err(|e| match e.kind() {
            std::io::ErrorKind::AddrInUse => format!("Another program is using the laser's network port ({PORT_FROM_LASER}). Close LightBurn or RDWorks, then try again."),
            _ => format!("the network port couldn't be opened ({e})"),
        })?;
        if let Some((_, socket)) = from {
            through(&s, socket);
        }
        let hello = crate::ruida::who_are_you();
        let mut found: BTreeSet<Ipv4Addr> = BTreeSet::new();
        let hear = |found: &mut BTreeSet<Ipv4Addr>, wait: Duration| {
            let until = Instant::now() + wait;
            let mut b = [0u8; 1500];
            loop {
                let _ = s.set_read_timeout(Some(until.saturating_duration_since(Instant::now()).max(Duration::from_millis(1))));
                if let Ok((n, std::net::SocketAddr::V4(from))) = s.recv_from(&mut b) {
                    if crate::ruida::is_ruida(&b[..n]) {
                        found.insert(*from.ip());
                    }
                }
                if Instant::now() >= until {
                    return;
                }
            }
        };
        for _ in 0..2 {
            for few in them.chunks(16) {
                for ip in few {
                    let _ = s.send_to(&hello, (*ip, PORT_TO_LASER));
                }
                hear(&mut found, Duration::from_millis(20));
            }
            hear(&mut found, Duration::from_millis(700));
            if !found.is_empty() {
                break;
            }
        }
        Ok(found.into_iter().collect())
    }

    /// Every address of a place, the typed one first.
    fn everyone(place: [u8; 3], typed: Option<Ipv4Addr>, mine: &[Ipv4Addr]) -> Vec<Ipv4Addr> {
        let [a, b, c] = place;
        let all = (1..255).map(|d| Ipv4Addr::new(a, b, c, d));
        typed.into_iter().filter(|t| t.octets()[..3] == place).chain(all.filter(|i| Some(*i) != typed)).filter(|i| !mine.contains(i)).collect()
    }

    /// Look for the laser everywhere it can be (home networks only), and leave the way to it open. `say` is told
    /// what is being tried.
    pub fn find(typed: Option<Ipv4Addr>, say: &dyn Fn(String)) -> Search {
        let mut log: Vec<String> = vec![format!("typed: {}", typed.map_or("nothing".into(), |t| t.to_string()))];
        let stop = |e: String, log: &[String]| Trouble { what: e, todo: vec!["Then press “Find My Laser” again.".into()], fixes: vec![Fix::Find], details: log.join("; "), ..Default::default() };
        // 1. the networks this computer is on already
        let near: Vec<Net> = nets().into_iter().filter(|n| n.ip.is_private()).collect();
        let mine: Vec<Ipv4Addr> = near.iter().map(|n| n.ip).collect();
        let mut homes: Vec<[u8; 3]> = Vec::new();
        for n in &near {
            let [a, b, c, _] = n.ip.octets();
            if !homes.contains(&[a, b, c]) {
                homes.push([a, b, c]);
            }
        }
        if !homes.is_empty() {
            say("Looking on your home network…".into());
        }
        for h in &homes {
            let v = ask(&everyone(*h, typed, &mine), None).map_err(|e| stop(e, &log))?;
            log.push(format!("home network {}.{}.{}: {}", h[0], h[1], h[2], v.len()));
            if !v.is_empty() {
                return Ok(v.into_iter().map(|ip| Found { ip, socket: String::new() }).collect());
            }
        }
        // 2. a cable from each network socket that isn't how the internet comes in, then 3. the network the
        // internet comes in through, for a laser that is on it with an address from another one
        let all = sockets();
        let route = std::fs::read_to_string("/proc/net/route").unwrap_or_default();
        let mut ways: Vec<(String, bool)> = all.iter().filter(|s| s.plugged && s.free).map(|s| (s.name.clone(), true)).collect();
        for name in internet(&route) {
            if !ways.iter().any(|w| w.0 == name) {
                ways.push((name, false));
            }
        }
        let mut there: Vec<(String, Ipv4Addr)> = Vec::new();
        for (socket, free) in ways {
            let places: Vec<[u8; 3]> = places(typed).into_iter().filter(|p| free || !homes.contains(p)).collect();
            say(if free { format!("Looking on the cable in network socket {socket}…") } else { "Looking for a laser with an address from another network…".into() });
            let me = match open_way(&socket, free, &places, typed) {
                Ok(me) => me,
                Err(e) => {
                    log.push(format!("{socket} couldn't be set up: {e}"));
                    continue;
                }
            };
            for (place, me) in places.iter().zip(&me) {
                match ask(&everyone(*place, typed, &[*me]), Some((*me, &socket))) {
                    Ok(v) if !v.is_empty() => {
                        // from now on only the way to this laser
                        let _ = keep_way(&socket, free, v[0]);
                        return Ok(v.into_iter().map(|ip| Found { ip, socket: socket.clone() }).collect());
                    }
                    Ok(_) => log.push(format!("{socket} from {me}: 0")),
                    Err(e) => log.push(format!("{socket} from {me}: {e}")),
                }
            }
            if free {
                let arp = std::fs::read_to_string("/proc/net/arp").unwrap_or_default();
                there.extend(on_the_cable(&arp, &socket).into_iter().map(|ip| (socket.clone(), ip)));
            }
            close_way(&socket, free, &places, &me);
        }
        log.push(format!("answered the call for an address: {}", there.iter().map(|t| format!("{} {}", t.0, t.1)).collect::<Vec<_>>().join(", ")));
        let l = Look { nets: nets(), sockets: all, seen: None };
        log.push(in_words(&l));
        let firewall = std::fs::read_to_string("/etc/ufw/ufw.conf").is_ok_and(|f| f.lines().any(|l| l.trim().eq_ignore_ascii_case("ENABLED=yes")));
        log.push(format!("firewall {}", if firewall { "on" } else { "off or unknown" }));
        Err(not_found(typed, &l, &there, firewall, &log))
    }

    /// Which devices answered when they were called on this socket (/proc/net/arp).
    pub(super) fn on_the_cable(arp: &str, socket: &str) -> Vec<Ipv4Addr> {
        arp.lines()
            .skip(1)
            .filter_map(|l| {
                let w: Vec<&str> = l.split_whitespace().collect();
                (w.len() >= 6 && w[5] == socket && w[2] != "0x0" && w[3] != "00:00:00:00:00:00").then(|| w[0].parse().ok())?
            })
            .collect()
    }

    fn nmcli(args: &[&str]) -> Result<String, String> {
        let out = Command::new("nmcli").env("LC_ALL", "C").args(args).stdin(Stdio::null()).output().map_err(|_| "this system doesn't have NetworkManager".to_string())?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).trim().trim_start_matches("Error: ").to_string())
        }
    }

    /// The network manager's way of writing "this place is on this cable". The high number keeps the computer's
    /// other networks first, so only what is sent through this socket on purpose goes there.
    fn on_link(place: [u8; 3], me: Ipv4Addr) -> String {
        format!("{}.{}.{}.0/24 0.0.0.0 9000 src={me}", place[0], place[1], place[2])
    }

    /// Give this computer an address of its own in each of these places on a network socket. A free socket gets
    /// settings of LaserCraft's own, used only when LaserCraft asks for them: with another cable in it, the
    /// computer's own settings count again. One with the internet keeps everything it has, and gets the addresses
    /// on top until the computer is restarted. Gives the addresses.
    fn open_way(socket: &str, free: bool, places: &[[u8; 3]], laser: Option<Ipv4Addr>) -> Result<Vec<Ipv4Addr>, String> {
        let nets = nets();
        // (what LaserCraft gave this socket before is replaced, so it isn't in the way)
        let taken: Vec<Ipv4Addr> = nets.iter().filter(|n| !free || n.name != socket).map(|n| n.ip).collect();
        let here = |me: &[Ipv4Addr]| self::nets().iter().any(|n| n.name == socket && me.contains(&n.ip));
        let me: Vec<Ipv4Addr> = places.iter().map(|p| next_to(laser.filter(|l| l.octets()[..3] == *p).unwrap_or(Ipv4Addr::new(p[0], p[1], p[2], 100)), &taken)).collect();
        let mut addresses: Vec<String> = me.iter().map(|a| format!("{a}/32")).collect();
        let mut routes: Vec<String> = places.iter().zip(&me).map(|(p, a)| on_link(*p, *a)).collect();
        if !free {
            nmcli(&["device", "modify", socket, "+ipv4.addresses", &addresses.join(","), "+ipv4.routes", &routes.join(",")])?;
            // it checks first that nobody else has these addresses
            let until = Instant::now() + Duration::from_secs(8);
            while !here(&me) {
                if Instant::now() > until {
                    close_way(socket, false, places, &me);
                    return Err("the address didn't come".into());
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            std::thread::sleep(Duration::from_millis(200));
            return Ok(me);
        }
        // Some controllers send every answer to their "gateway", which is x.x.x.1 as they come. On a cable of
        // its own this computer can be that too, unless the home network has the same numbers.
        for p in places {
            let one = Ipv4Addr::new(p[0], p[1], p[2], 1);
            if laser != Some(one) && !nets.iter().any(|n| n.name != socket && n.reaches(one)) {
                addresses.push(format!("{one}/32"));
            }
        }
        if let Some(l) = laser {
            routes.push(format!("{l}/32"));
        }
        let _ = nmcli(&["connection", "delete", "id", CABLE]);
        nmcli(&["connection", "add", "type", "ethernet", "con-name", CABLE, "ifname", socket, "autoconnect", "no", "ipv4.method", "manual", "ipv4.addresses", &addresses.join(","), "ipv4.routes", &routes.join(","), "ipv4.never-default", "yes", "ipv6.method", "disabled"])?;
        let up = std::thread::spawn(|| nmcli(&["--wait", "30", "connection", "up", "id", CABLE]));
        // the socket has its address before NetworkManager has done everything around it: that's all it takes
        loop {
            if here(&me) {
                // (the others come with it)
                std::thread::sleep(Duration::from_millis(200));
                return Ok(me);
            }
            if up.is_finished() {
                return match up.join() {
                    Ok(Err(e)) => {
                        let _ = nmcli(&["connection", "delete", "id", CABLE]);
                        Err(e)
                    }
                    _ => Ok(me),
                };
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Take the addresses away again: no laser there.
    fn close_way(socket: &str, free: bool, places: &[[u8; 3]], me: &[Ipv4Addr]) {
        if free {
            let _ = nmcli(&["connection", "delete", "id", CABLE]);
            return;
        }
        let addresses: Vec<String> = me.iter().map(|a| format!("{a}/32")).collect();
        let routes: Vec<String> = places.iter().zip(me).map(|(p, a)| on_link(*p, *a)).collect();
        let _ = nmcli(&["device", "modify", socket, "-ipv4.addresses", &addresses.join(","), "-ipv4.routes", &routes.join(",")]);
    }

    /// The laser was found: leave only the way to it.
    fn keep_way(socket: &str, free: bool, laser: Ipv4Addr) -> Result<(), String> {
        let [a, b, c, _] = laser.octets();
        if !free {
            undo_cable(socket);
        }
        open_way(socket, free, &[[a, b, c]], Some(laser)).map(|_| ())
    }

    /// Before connecting: is the way that was found earlier open? If not, open it.
    pub fn wake_cable(socket: &str, laser: Ipv4Addr) -> Result<(), String> {
        if nets().iter().any(|n| n.name == socket && n.ip != laser && n.reaches(laser)) {
            return Ok(());
        }
        match sockets().iter().find(|s| s.name == socket) {
            Some(s) if !s.plugged => Err("no signal".into()),
            Some(s) => keep_way(socket, s.free, laser),
            // Wi-Fi isn't in the list of sockets
            None => keep_way(socket, false, laser),
        }
    }

    /// Forget the cable's settings: the socket works as before.
    pub fn undo_cable(socket: &str) {
        let _ = nmcli(&["connection", "delete", "id", CABLE]);
        if !sockets().iter().any(|s| s.name == socket && s.free) {
            let _ = nmcli(&["device", "reapply", socket]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> Ipv4Addr {
        s.parse().unwrap()
    }
    fn net(name: &str, a: &str) -> Net {
        Net { name: name.into(), ip: ip(a), mask: ip("255.255.255.0") }
    }
    fn socket(plugged: bool, free: bool) -> Socket {
        Socket { name: "enp1s0".into(), plugged, free, ..Default::default() }
    }
    fn why(laser: &str, nets: Vec<Net>, sockets: Vec<Socket>, seen: Option<bool>) -> Trouble {
        why_no_answer(ip(laser), &Look { nets, sockets, seen }, "x".into())
    }

    /// Every way the network can be wrong gets its own explanation, and the button that can help.
    #[test]
    fn the_network_trouble_is_named() {
        let says = |t: &Trouble, w: &str| t.todo.iter().any(|x| x.contains(w));
        // the same address on both
        let t = why("192.168.1.100", vec![net("enp1s0", "192.168.1.100")], vec![socket(true, true)], None);
        assert!(t.what.contains("own address") && says(&t, "two houses"), "{t:?}");
        // other numbers than the home network
        let t = why("192.168.1.100", vec![net("wlo1", "10.0.0.7")], vec![socket(true, true)], None);
        assert!(t.what.contains("same network yet") && t.todo.len() == 1, "{t:?}");
        // a dark socket, with the chip that is known for it
        let t = why("192.168.1.100", vec![net("eno1", "10.0.0.7")], vec![Socket { name: "eno1".into(), plugged: true, ..Default::default() }, Socket { fussy: true, ..socket(false, true) }], None);
        assert!(says(&t, "1 of this computer's 2 network sockets") && says(&t, "I226"), "{t:?}");
        // no network at all
        let t = why("192.168.1.100", vec![], vec![socket(false, true)], None);
        assert!(t.what.contains("isn't connected") && says(&t, "no signal") && !says(&t, "I226"), "{t:?}");
        // something else lives there, or nobody
        let t = why("192.168.1.100", vec![net("wlo1", "192.168.1.7")], vec![], Some(true));
        assert!(t.what.contains("Something is switched on"), "{t:?}");
        let t = why("192.168.1.100", vec![net("wlo1", "192.168.1.7")], vec![], Some(false));
        assert!(t.what.contains("Nothing answered"), "{t:?}");
        assert_eq!(t.fixes, vec![Fix::Find]);
        assert!(t.text().contains("LaserCraft ") && t.text().contains("- "));
    }

    #[test]
    fn an_empty_search_says_what_was_tried() {
        let home = vec![net("eno1", "192.168.0.7")];
        let lan = Socket { name: "eno1".into(), plugged: true, ..Default::default() };
        let look = |s: Socket| Look { nets: home.clone(), sockets: vec![lan.clone(), s], seen: None };
        let t = not_found(Some(ip("192.168.5.100")), &look(socket(true, true)), &[], false, &[]);
        assert!(t.what.contains("signal on the cable") && t.by_hand.is_none(), "{t:?}");
        assert!(t.todo.iter().any(|x| x.contains("192.168.5. or 192.168.1. or 192.168.0.")), "{t:?}");
        let t = not_found(None, &look(socket(true, true)), &[("enp1s0".into(), ip("192.168.1.100"))], true, &["a".into(), "b".into()]);
        assert!(t.what.contains("192.168.1.100") && t.by_hand.as_deref().unwrap().contains("40200") && t.details == "a; b", "{t:?}");
        let t = not_found(None, &look(socket(false, true)), &[], false, &[]);
        assert!(t.what.contains("on your network") && t.todo[0].contains("1 of this computer's 2"), "{t:?}");
        // public addresses are never asked
        assert_eq!(places(Some(ip("8.8.8.8"))).len(), 4);
        assert_eq!(places(Some(ip("192.168.0.9")))[0], [192, 168, 0]);
    }

    #[test]
    fn an_address_next_to_the_laser_is_free() {
        assert_eq!(next_to(ip("192.168.1.100"), &[]), ip("192.168.1.237"));
        assert_eq!(next_to(ip("192.168.1.237"), &[ip("192.168.1.236")]), ip("192.168.1.235"));
        // our own cable's address (a network of its own) counts as next to the laser
        let mine = Net { name: "e".into(), ip: ip("192.168.1.50"), mask: ip("255.255.255.255") };
        assert!(mine.reaches(ip("192.168.1.100")) && !mine.reaches(ip("192.168.2.100")));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn linux_tables_are_read() {
        let arp = "IP address       HW type     Flags       HW address            Mask     Device\n192.168.1.100    0x1         0x0         00:00:00:00:00:00     *        enp1s0\n192.168.1.1      0x1         0x2         aa:bb:cc:dd:ee:ff     *        wlo1\n";
        assert_eq!(live::heard(arp, ip("192.168.1.100")), Some(false));
        assert_eq!(live::heard(arp, ip("192.168.1.1")), Some(true));
        assert_eq!(live::heard(arp, ip("192.168.1.10")), None);
        assert_eq!(live::on_the_cable(arp, "wlo1"), vec![ip("192.168.1.1")]);
        assert!(live::on_the_cable(arp, "enp1s0").is_empty());
        let route = "Iface\tDestination\tGateway\nwlo1\t00000000\t0101A8C0\nwlo1\t0001A8C0\t00000000\n";
        assert_eq!(live::internet(route).into_iter().collect::<Vec<_>>(), vec!["wlo1"]);
    }

    /// The script that runs after the password: with stand-ins for the system's own commands.
    #[cfg(target_os = "linux")]
    #[test]
    fn allowing_usb_installs_the_rule() {
        let d = std::env::temp_dir().join(format!("lc-allow-{}", std::process::id()));
        let bin = d.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let log = d.join("log");
        for c in ["udevadm", "getfacl", "setfacl", "chown", "stat", "usermod"] {
            let f = bin.join(c);
            std::fs::write(&f, format!("#!/bin/sh\necho \"{c} $*\" >> '{}'\n{}\n", log.display(), if c == "stat" { "echo dialout" } else { "" })).unwrap();
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let run = |port: &str| {
            let _ = std::fs::remove_file(&log);
            let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
            // SAFETY: asks for this user's number
            let me = unsafe { libc::getuid() };
            let ok = std::process::Command::new("/bin/sh").args(["-c", live::ALLOW, "lasercraft", "THE RULE", port]).env("PATH", path).env("PKEXEC_UID", me.to_string()).env("LASERCRAFT_RULES", d.join("etc/rules.d")).status().unwrap().success();
            assert!(ok);
            std::fs::read_to_string(&log).unwrap()
        };
        let l = run("/dev/ttyUSB0");
        assert_eq!(std::fs::read_to_string(d.join("etc/rules.d/70-lasercraft.rules")).unwrap(), "THE RULE\n");
        assert!(l.contains("udevadm control --reload") && l.contains("setfacl -m u:") && l.contains("usermod -aG dialout"), "{l}");
        // a K40 has no serial port, and nothing but a laser's port is ever touched
        for other in ["", "/dev/sda", "/etc/passwd"] {
            let l = run(other);
            assert!(l.contains("udevadm trigger") && !l.contains("setfacl") && !l.contains("chown") && !l.contains("usermod"), "{other}: {l}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
