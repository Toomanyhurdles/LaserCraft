//! Getting connected to a laser: finding out what is in the way, saying it plainly, and putting it right.
//! - USB on Linux: only some users may use a USB serial port. `allow` installs the rule that lets the person at
//!   this computer use lasers, after Linux's own password window (pkexec). No terminal, no logging out.
//! - Network: `why_no_answer` looks at both addresses and the cable, `find` asks every address nearby whether
//!   it's a Ruida, and `cable` sets up a network socket for a cable that goes straight to the laser.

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
    /// Set up this network socket for a cable straight to the laser.
    Cable { socket: String, laser: Ipv4Addr },
    /// Look for the laser on the network.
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
#[derive(Clone, Debug, PartialEq)]
pub struct Socket {
    pub name: String,
    /// There is a live device at the other end of its cable.
    pub plugged: bool,
    /// Nothing is lost by using it for the laser: the internet doesn't come in through it alone.
    pub free: bool,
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
    // a socket whose cable may go to the laser, unless it's set up for it already
    let set = |s: &Socket| look.nets.iter().any(|n| n.name == s.name && n.ip != laser && n.reaches(laser));
    let socket = look.sockets.iter().find(|s| s.plugged && s.free && !set(s));
    let cable = socket.map(|s| Fix::Cable { socket: s.name.clone(), laser });
    let fix = |find: bool| cable.iter().cloned().chain(find.then_some(Fix::Find)).collect::<Vec<_>>();
    let straight = "Does a network cable go straight from this computer to the laser? Then press “Set Up the Cable”: LaserCraft does the computer's side for you.".to_string();
    let t = |what: String, todo: Vec<String>, fixes: Vec<Fix>| Trouble { what, todo, fixes, by_hand: None, details: details.clone() };
    if look.nets.iter().any(|n| n.ip == laser) {
        let mut todo = vec![
            "The laser and the computer each need their own address: the first three numbers the same, the last one different. Like two houses in the same street.".to_string(),
            "Type the address from the laser's own screen here, not the computer's.".into(),
        ];
        if cable.is_some() {
            todo.push(straight);
        }
        return t(format!("{laser} is this computer's own address, so LaserCraft was calling this computer instead of the laser."), todo, fix(true));
    }
    let near = look.nets.iter().any(|n| n.reaches(laser));
    if !near {
        // where the computer is, without the addresses a socket gives itself when nobody answers
        let home = look.nets.iter().find(|n| !n.ip.is_link_local());
        let mut todo = Vec::new();
        if cable.is_some() {
            todo.push(straight);
        } else if !look.sockets.is_empty() && look.sockets.iter().all(|s| !s.plugged) {
            todo.push("There is no signal on this computer's network socket. If the laser's cable goes in there: switch the laser on, and push both ends of the cable in until they click.".into());
        }
        let what = match home {
            Some(n) => {
                let ip = if n.ip.octets()[3] == 100 { 101 } else { 100 };
                todo.push(format!("Is the laser plugged into your internet box (router) instead? Then change the address on the laser's own screen so it starts with {} too, for example {}{ip}, and type that address here.", start(n.ip), start(n.ip)));
                format!("The laser and this computer aren't on the same network. The laser's address starts with {}, this computer's with {}", start(laser), start(n.ip))
            }
            None => "This computer isn't connected to a network, so it can't reach the laser.".into(),
        };
        return t(what, todo, fix(home.is_some()));
    }
    let mut todo = Vec::new();
    if cable.is_some() {
        todo.push(straight);
    }
    let what = if look.seen == Some(true) {
        todo.push("Is LightBurn or RDWorks open, here or on another computer? Close it: the laser talks to one program at a time.".into());
        todo.push("Look at the laser's own screen: is its address really this one? Another device may have the same address. “Find My Laser” looks at all addresses nearby.".into());
        format!("Something is switched on at {laser}, but it didn't answer like a Ruida laser.")
    } else {
        todo.push("Is the laser on, and is its network cable pushed in at both ends? The laser's network socket usually has small lights that blink.".into());
        todo.push(format!("Compare all four numbers with the laser's own screen: here it says {laser}. “Find My Laser” looks at all addresses nearby."));
        format!("Nothing answered at {laser}.")
    };
    t(what, todo, fix(true))
}

/// A free address for this computer next to the laser's.
fn next_to(laser: Ipv4Addr, taken: &[Ipv4Addr]) -> Ipv4Addr {
    let [a, b, c, d] = laser.octets();
    [50u8, 51, 52, 60, 70, 80, 150, 160, 170, 180, 210, 220].iter().filter(|x| **x != d).map(|x| Ipv4Addr::new(a, b, c, *x)).find(|ip| !taken.contains(ip)).unwrap_or(Ipv4Addr::new(a, b, c, if d == 49 { 48 } else { 49 }))
}

/// A Ruida found on the network.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub ip: Ipv4Addr,
}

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
                Some(Socket { plugged: read(format!("{}/carrier", p.display())) == "1", free: !net.contains(&name) || net.len() > 1, name })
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
        let sockets: Vec<String> = l.sockets.iter().map(|s| format!("{} {}{}", s.name, if s.plugged { "plugged in" } else { "no signal" }, if s.free { "" } else { ", carries the internet" })).collect();
        format!("this computer: {}; sockets: {}; heard at that address: {}", if nets.is_empty() { "no address".into() } else { nets.join(", ") }, if sockets.is_empty() { "unknown".into() } else { sockets.join(", ") }, match l.seen { Some(true) => "something", Some(false) => "nothing", None => "not known" })
    }

    /// Ask every address nearby (home networks only) whether it's a Ruida. Also: how many were asked.
    pub fn find(also: Option<Ipv4Addr>) -> Result<(Vec<Found>, usize), String> {
        let s = std::net::UdpSocket::bind(("0.0.0.0", PORT_FROM_LASER)).map_err(|_| format!("Another program is using the laser's network port ({PORT_FROM_LASER}). Close LightBurn or RDWorks, then try again."))?;
        let mine: BTreeSet<Ipv4Addr> = nets().iter().map(|n| n.ip).collect();
        let mut ask: BTreeSet<Ipv4Addr> = also.into_iter().filter(|a| a.is_private()).collect();
        for ip in mine.iter().filter(|i| i.is_private()) {
            let [a, b, c, _] = ip.octets();
            ask.extend((1..255).map(|d| Ipv4Addr::new(a, b, c, d)));
        }
        let ask: Vec<Ipv4Addr> = ask.into_iter().filter(|i| !mine.contains(i)).collect();
        let hello = crate::ruida::who_are_you();
        let mut found: BTreeSet<Ipv4Addr> = BTreeSet::new();
        let mut hear = |wait: Duration| {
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
            for few in ask.chunks(16) {
                for ip in few {
                    let _ = s.send_to(&hello, (*ip, PORT_TO_LASER));
                }
                hear(Duration::from_millis(20));
            }
            hear(Duration::from_millis(1200));
        }
        Ok((found.into_iter().map(|ip| Found { ip }).collect(), ask.len()))
    }

    fn nmcli(args: &[&str]) -> Result<String, String> {
        let out = Command::new("nmcli").env("LC_ALL", "C").args(args).stdin(Stdio::null()).output().map_err(|_| "this system doesn't have NetworkManager".to_string())?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).trim().trim_start_matches("Error: ").to_string())
        }
    }

    /// Set up a network socket for a cable straight to the laser, and use it now. Only the laser's address goes
    /// through it, so Wi-Fi and internet stay as they are, and it's only used when LaserCraft asks for it: with
    /// another cable in the socket, the computer's own settings count again. Gives this computer's new address.
    pub fn cable(socket: &str, laser: Ipv4Addr) -> Result<Ipv4Addr, String> {
        let taken: Vec<Ipv4Addr> = nets().iter().filter(|n| n.name != socket).map(|n| n.ip).collect();
        let me = next_to(laser, &taken);
        let _ = nmcli(&["connection", "delete", "id", CABLE]);
        nmcli(&["connection", "add", "type", "ethernet", "con-name", CABLE, "ifname", socket, "autoconnect", "no", "ipv4.method", "manual", "ipv4.addresses", &format!("{me}/32"), "ipv4.routes", &format!("{laser}/32"), "ipv4.never-default", "yes", "ipv6.method", "disabled"])?;
        let up = std::thread::spawn(|| nmcli(&["--wait", "30", "connection", "up", "id", CABLE]));
        // the socket has its address before NetworkManager has done everything around it: that's all it takes
        loop {
            if nets().iter().any(|n| n.name == socket && n.ip == me) {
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

    /// Before connecting: is the cable that was set up earlier in use? If not, use it.
    pub fn wake_cable(socket: &str, laser: Ipv4Addr) -> Result<(), String> {
        if nets().iter().any(|n| n.name == socket && n.ip != laser && n.reaches(laser)) || !sockets().iter().any(|s| s.name == socket && s.plugged && s.free) {
            return Ok(());
        }
        cable(socket, laser).map(|_| ())
    }

    /// Forget the cable's settings: the socket works as before.
    pub fn undo_cable() {
        let _ = nmcli(&["connection", "delete", "id", CABLE]);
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
        Socket { name: "enp1s0".into(), plugged, free }
    }
    fn why(laser: &str, nets: Vec<Net>, sockets: Vec<Socket>, seen: Option<bool>) -> Trouble {
        why_no_answer(ip(laser), &Look { nets, sockets, seen }, "x".into())
    }

    /// Every way the network can be wrong gets its own explanation, and only the buttons that can help.
    #[test]
    fn the_network_trouble_is_named() {
        let cable = Fix::Cable { socket: "enp1s0".into(), laser: ip("192.168.1.100") };
        // the same address on both
        let t = why("192.168.1.100", vec![net("enp1s0", "192.168.1.100")], vec![socket(true, true)], None);
        assert!(t.what.contains("own address"), "{}", t.what);
        assert_eq!(t.fixes, vec![cable.clone(), Fix::Find]);
        // a cable to the laser, the computer on Wi-Fi with other numbers
        let t = why("192.168.1.100", vec![net("wlo1", "10.0.0.7")], vec![socket(true, true)], None);
        assert!(t.what.contains("same network") && t.todo[0].contains("straight"), "{t:?}");
        assert!(t.todo[1].contains("10.0.0.100"), "{t:?}");
        assert_eq!(t.fixes[0], cable);
        // the same, but the Wi-Fi happens to have the laser's numbers
        let t = why("192.168.1.100", vec![net("wlo1", "192.168.1.7")], vec![socket(true, true)], Some(false));
        assert!(t.what.contains("Nothing answered"), "{t:?}");
        assert_eq!(t.fixes, vec![cable, Fix::Find]);
        // the socket is how the internet comes in: never offered
        let t = why("192.168.1.100", vec![net("enp1s0", "192.168.0.7")], vec![socket(true, false)], None);
        assert_eq!(t.fixes, vec![Fix::Find]);
        assert!(t.todo[0].contains("192.168.0.100"), "{t:?}");
        // no signal on the cable
        let t = why("192.168.1.100", vec![net("wlo1", "10.0.0.7")], vec![socket(false, true)], None);
        assert!(t.todo[0].contains("no signal"), "{t:?}");
        // no network at all
        let t = why("192.168.1.100", vec![], vec![socket(false, true)], None);
        assert!(t.what.contains("isn't connected") && t.fixes.is_empty(), "{t:?}");
        // something else lives there
        let t = why("192.168.1.100", vec![net("wlo1", "192.168.1.7")], vec![], Some(true));
        assert!(t.what.contains("Something is switched on"), "{t:?}");
        assert!(t.text().contains("LaserCraft ") && t.text().contains("- "));
    }

    #[test]
    fn an_address_next_to_the_laser_is_free() {
        assert_eq!(next_to(ip("192.168.1.100"), &[]), ip("192.168.1.50"));
        assert_eq!(next_to(ip("192.168.1.50"), &[ip("192.168.1.51")]), ip("192.168.1.52"));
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
