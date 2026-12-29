//! What the Laser and Move panels do: connect, move the head, frame, start and stop, for G-code lasers and Ruida
//! controllers alike.

use crate::app::{App, SideTab};
use crate::gcode::{self, Controller, Family};
use crate::geom::*;
use crate::laser::{Cmd, Laser};
use crate::ruida::{self, Note};

/// The fastest a Ruida's head is moved from here (mm/s).
const MAX_MOVE_SPEED: f64 = 300.0;

/// What the program knows about the job in the laser.
#[derive(Default)]
pub struct Work {
    /// The artboard being burned (its id), to mark it done.
    pub board: Option<u64>,
    /// The job is a recut of marked places.
    pub recut: bool,
    /// How much of the job has been sent (done, all).
    pub sending: Option<(usize, usize)>,
    /// Files in the Ruida's memory, once they've been read.
    pub files: Option<Vec<String>>,
    /// Waiting for the list of files.
    pub reading_files: bool,
    /// The file chosen in the list, to confirm before it runs.
    pub file_to_run: Option<usize>,
    /// The work area the Ruida says it has, mm.
    pub bed: Option<(f64, f64)>,
    /// Where the head was when the job was started, mm on the bed.
    pub from: Option<P2>,
}

impl App {
    pub fn is_ruida(&self) -> bool {
        self.settings.device.controller == Controller::Ruida
    }

    /// Can the head be moved from here (jog, go to a point)?
    pub fn can_move(&self) -> bool {
        self.settings.device.controller.family() == Family::GCode || self.is_ruida()
    }

    /// Why a laser button can't do anything right now, in plain words. `None`: it can.
    pub fn why_not(&self, a: crate::actions::Action) -> Option<String> {
        use crate::actions::Action as A;
        if self.enabled(a) {
            return None;
        }
        let kind = self.settings.device.controller;
        Some(match a {
            A::LaserStart | A::LaserFrame | A::LaserFrameShape | A::LaserSend | A::ExportGcode if self.cut_selected && self.sel.is_empty() => "Cut Selected Graphics is on, but nothing is selected.".into(),
            A::LaserStart | A::LaserFrame | A::LaserFrameShape | A::LaserSend | A::ExportGcode if self.nothing_to_burn() => match self.doc.boards.is_empty() {
                true => "There is nothing to burn yet: draw or import something first.".into(),
                false => "There is nothing on this artboard yet.".into(),
            },
            A::LaserStop | A::LaserPause | A::LaserHome if (kind.family() == Family::GCode || self.is_ruida()) && !self.laser.connected => "No laser is connected, so there is nothing to control. If your laser is running, use its own control panel or emergency stop.".into(),
            _ => format!("{} doesn't work with this kind of laser. Use the laser's own control panel.", a.label()),
        })
    }

    /// Connect to the laser, or disconnect.
    pub fn connect_laser(&mut self, now: f64) {
        self.open_panel(SideTab::Laser);
        if self.laser.connected {
            self.laser.send(Cmd::Disconnect);
            return;
        }
        if self.is_ruida() {
            #[cfg(not(target_arch = "wasm32"))]
            {
                let d = &mut self.settings.device;
                let via = if d.by_network {
                    if d.ip.trim().is_empty() {
                        self.find_laser();
                        return;
                    }
                    ruida::Via::Net(d.ip.trim().to_string(), d.cable.clone())
                } else {
                    // the port it had last time, or the one that looks like a Ruida
                    if d.port.is_empty() || !Laser::ports().contains(&d.port) {
                        d.port = Laser::ruida_port().unwrap_or_default();
                    }
                    if d.port.is_empty() {
                        self.ports = Laser::ports();
                        self.help_link.show(crate::link::Trouble {
                            what: "No Ruida laser found on a USB cable.".into(),
                            todo: vec![
                                "Switch the laser on, and plug its USB cable in at both ends.".into(),
                                "Many lasers have two USB sockets. One is for memory sticks. The cable goes in the other one, often marked PC.".into(),
                                "Then press Try Again.".into(),
                            ],
                            details: format!("USB ports: {}", if self.ports.is_empty() { "none".into() } else { self.ports.join(", ") }),
                            ..Default::default()
                        });
                        return;
                    }
                    ruida::Via::Usb(d.port.clone())
                };
                self.laser.state = "Connecting…".into();
                self.laser.send(Cmd::ConnectRuida(via));
            }
            #[cfg(target_arch = "wasm32")]
            self.error("A Ruida laser can't be connected from the browser. Use Save RD File, or the desktop program.", now);
            return;
        }
        if self.settings.device.port.is_empty() && !cfg!(target_arch = "wasm32") {
            // in the browser there are no port names to choose from: the driver has the port already
            self.ports = Laser::ports();
            self.toast("Choose the laser's port in the Laser panel, then press Connect.", now);
        } else {
            self.laser.send(Cmd::Connect { port: self.settings.device.port.clone(), baud: self.settings.device.baud });
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn ruida(&self, d: ruida::Do) {
        self.laser.send(Cmd::Ruida(d));
    }
    #[cfg(target_arch = "wasm32")]
    fn ruida(&self, _d: ruida::Do) {}

    /// A Ruida counts from its home corner: has the user said which one that is?
    fn corner_known(&mut self, now: f64) -> bool {
        if self.settings.device.home_set {
            return true;
        }
        self.open_panel(SideTab::Laser);
        self.error("First choose your laser's home corner in the Laser panel: the corner the head goes to when you turn the laser on.", now);
        false
    }

    /// Bed points (mm from the front-left) as the Ruida's own numbers.
    fn ruida_points(&self, pts: &[P2]) -> Vec<P2> {
        let ax = ruida::axes(&self.settings.device);
        pts.iter().map(|p| ax.to_laser(*p)).collect()
    }

    fn move_speed(&self) -> f64 {
        self.settings.device.rapid_speed.clamp(1.0, MAX_MOVE_SPEED)
    }

    /// Move the head by this much (mm), laser off.
    pub fn jog(&mut self, dx: f64, dy: f64, now: f64) {
        if !self.is_ruida() {
            self.send_gcode(vec![format!("$J=G91 G21 X{dx:.3} Y{dy:.3} F3000")], now);
            return;
        }
        if !self.laser.connected || !self.corner_known(now) {
            return;
        }
        let from = p2(self.laser.pos.0, self.laser.pos.1);
        self.go_ruida(vec![from + p2(dx, dy)], now);
    }

    /// Send the Ruida's head through bed points, kept on the bed.
    fn go_ruida(&mut self, pts: Vec<P2>, now: f64) {
        if !self.laser.state.starts_with("Idle") && !self.laser.state.starts_with("Moving") {
            self.error(format!("The head can't be moved while the laser says \u{201c}{}\u{201d}.", self.laser.state), now);
            return;
        }
        let (w, h) = (self.settings.device.width, self.settings.device.height);
        let pts: Vec<P2> = pts.iter().map(|p| p2(p.x.clamp(0.0, w), p.y.clamp(0.0, h))).collect();
        self.ruida(ruida::Do::Go(self.ruida_points(&pts), self.move_speed()));
    }

    /// Move the head to a point on the bed, laser off (Position Laser).
    pub fn go_to(&mut self, p: P2, now: f64) {
        if !self.laser.connected {
            self.toast("Connect to the laser first (Laser panel).", now);
            return;
        }
        let bed = gcode::bed_box(&self.settings.device);
        if !bed.contains(p) {
            self.toast("That point is off the laser's bed.", now);
            return;
        }
        if self.is_ruida() {
            if self.corner_known(now) {
                self.go_ruida(vec![p], now);
            }
            return;
        }
        let Some(o) = self.laser.origin else {
            self.error("The origin was moved before the laser was homed, so LaserCraft can't tell where this point is. Home the laser first.", now);
            return;
        };
        self.send_gcode(vec!["M5".into(), "G90 G21".into(), format!("G0 X{:.3} Y{:.3}", p.x - o.0, p.y - o.1)], now);
    }

    /// The point on the bed that jobs count from: the saved user origin when jobs start from it, otherwise the
    /// laser's own zero.
    pub fn origin_point(&self) -> P2 {
        let js = self.settings.job_start;
        if js.from == gcode::StartFrom::UserOrigin {
            return p2(js.user_origin.0, js.user_origin.1);
        }
        if self.is_ruida() {
            return ruida::axes(&self.settings.device).zero;
        }
        let (o, ax) = (self.laser.origin.unwrap_or((0.0, 0.0)), self.gcode_axes());
        if self.laser.g92 {
            p2(o.0, o.1)
        } else {
            ax.zero
        }
    }

    /// The job as a Ruida takes it: (the job, its commands), or why not.
    fn ruida_job(&mut self, for_file: bool, now: f64) -> Option<(gcode::Job, Vec<Vec<u8>>)> {
        if !self.corner_known(now) {
            return None;
        }
        let place = match self.job_placement(for_file) {
            Ok(p) => p,
            Err(e) => {
                self.error(e, now);
                return None;
            }
        };
        let job = self.machine_job_at(&place);
        if job.skipped_outside > 0 {
            self.error(format!("{} shape(s) outside the laser's bed are left out of this job.", job.skipped_outside), now);
        }
        if !job.moves.iter().any(|m| m.power > 0.0) {
            self.job = Some(job);
            self.error("Nothing to burn: no layer with Output switched on has shapes inside the laser's bed.", now);
            return None;
        }
        let cuts = self.burn_doc().cuts.clone();
        let cmds = ruida::commands(&job, &self.settings.device, &cuts, place.relative);
        Some((job, cmds))
    }

    /// The .rd file for a USB stick.
    pub fn rd_bytes(&mut self, now: f64) -> Option<(gcode::Job, Vec<u8>)> {
        let (job, cmds) = self.ruida_job(true, now)?;
        Some((job, ruida::rd_file(&cmds)))
    }

    /// Start on a Ruida: send the job, and it runs.
    pub fn ruida_start(&mut self, now: f64) {
        if !self.laser.connected {
            self.job = Some(self.design_job());
            self.preview_on = true;
            self.open_panel(SideTab::Laser);
            self.toast("No laser connected — showing the preview instead. Press Connect in the Laser panel, or use Save RD File.", now);
            return;
        }
        if !self.laser.state.starts_with("Idle") {
            self.error(format!("The laser says \u{201c}{}\u{201d}. Wait until it's Idle, then press Start again.", self.laser.state), now);
            return;
        }
        let Some((job, cmds)) = self.ruida_job(false, now) else { return };
        let pieces = ruida::pieces(&cmds);
        self.work.sending = Some((0, pieces.len()));
        self.work.board = self.active_board_id();
        self.work.recut = false;
        self.work.from = Some(p2(self.laser.pos.0, self.laser.pos.1));
        self.ruida(ruida::Do::Run(pieces));
        self.job_started = None;
        self.job_finished_after = None;
        self.job_estimate = job.seconds;
        self.job = Some(job);
        self.advance_variable_text(now);
    }

    /// Send: put the job in the Ruida's memory without running it.
    pub fn ruida_store(&mut self, now: f64) {
        if !self.laser.connected {
            self.toast("Connect to the laser first (Laser panel).", now);
            return;
        }
        let name = self.job_name();
        let Some((job, cmds)) = self.ruida_job(false, now) else { return };
        let pieces = ruida::pieces(&cmds);
        self.work.sending = Some((0, pieces.len()));
        self.ruida(ruida::Do::Store(pieces, ruida::file_name(&name)));
        self.job = Some(job);
    }

    /// Ask the Ruida for the files in its memory.
    pub fn read_files(&mut self, now: f64) {
        if !self.laser.connected || !self.is_ruida() {
            self.toast("Connect to the laser first (Laser panel).", now);
            return;
        }
        self.work.reading_files = true;
        self.ruida(ruida::Do::ListFiles);
    }

    pub fn run_file(&mut self, n: usize) {
        self.work.board = None;
        self.work.recut = false;
        self.job_estimate = 0.0;
        self.job_finished_after = None;
        self.work.from = Some(p2(self.laser.pos.0, self.laser.pos.1));
        self.ruida(ruida::Do::RunFile(n));
    }

    /// Home, on a Ruida.
    pub fn ruida_home(&mut self) {
        self.ruida(ruida::Do::Home);
    }

    pub fn ruida_pause(&mut self, now: f64) {
        let paused = self.laser.state.starts_with("Hold");
        if !paused && !self.laser.state.starts_with("Run") && self.job_started.is_none() {
            self.toast("Nothing is running, so there is nothing to pause.", now);
            return;
        }
        self.ruida(if paused { ruida::Do::Resume } else { ruida::Do::Pause });
    }

    pub fn ruida_stop(&mut self, now: f64) {
        self.work.sending = None;
        self.ruida(ruida::Do::Stop);
        self.toast("Stop was sent to the laser. Check that it has really stopped.", now);
    }

    /// Frame the job: along its outer box, or (`shape`) along the line around its shapes like a rubber band.
    /// The laser is off.
    pub fn frame(&mut self, shape: bool, now: f64) {
        if !self.laser.connected {
            self.toast("Connect to a laser first (Laser panel).", now);
            return;
        }
        if self.is_ruida() && !self.corner_known(now) {
            return;
        }
        // frame exactly what Start would burn (shapes off the bed, hidden layers and construction lines
        // are left out; with a rotary, where the rotary will actually move; placed as Start from says)
        let place = match self.job_placement(false) {
            Ok(p) => p,
            Err(e) => {
                self.error(e, now);
                return;
            }
        };
        let job = self.machine_job_at(&place);
        let pts = if shape { around(&job) } else { box_of(&job) };
        if pts.is_empty() {
            self.job = Some(job);
            self.error("Nothing to frame: no layer with Output switched on has shapes inside the bed.", now);
            return;
        }
        if self.is_ruida() {
            // and back to where it was, like after a job
            let mut pts = pts;
            if self.settings.job_start.finish == gcode::Finish::Back && job.return_to.is_none() {
                pts.push(p2(self.laser.pos.0, self.laser.pos.1));
            }
            self.go_ruida(pts, now);
            self.job = Some(job);
            return;
        }
        let mut lines = gcode::frame_lines(&pts, self.settings.device.rapid_speed);
        if self.rotary_on() && self.settings.device.rotary.axis == crate::rotary::RotaryAxis::A {
            lines = lines.iter().map(|l| crate::rotary::y_to_a(l).trim_end().to_string()).collect();
        }
        self.warn_if_not_homed(now);
        self.send_placed(lines, &job, &place, now);
        self.job = Some(job);
    }

    /// Once a frame: news from the laser, and is the job done? True: something changed.
    pub fn laser_tick(&mut self, now: f64) -> bool {
        let news = self.laser.poll();
        while let Some(n) = self.laser.notes.pop_front() {
            self.laser_note(n, now);
        }
        // a G-code job is done when all its lines were taken and the head is still
        let (sent, total) = self.laser.progress;
        if let (Some(start), false) = (self.job_started, self.laser.ruida) {
            if total > 0 && sent >= total && self.laser.state.starts_with("Idle") {
                self.job_started = None;
                self.job_ended(now - start, true, now);
            }
        }
        news
    }

    pub(crate) fn laser_note(&mut self, n: Note, now: f64) {
        match n {
            Note::Ready => {
                self.help_link.solved();
                self.toast("Connected to the laser.", now);
            }
            Note::Trouble(t) => self.help_link.show(t),
            Note::Sending(a, b) => self.work.sending = Some((a, b)),
            Note::Sent => {
                self.work.sending = None;
                self.toast("The job is in the laser.", now);
            }
            Note::Stored(name) => {
                self.work.sending = None;
                self.toast(format!("Stored in the laser's memory as {name}. Start it at the laser, or from File List."), now);
            }
            Note::Started => {
                self.job_started = Some(now);
                self.job_finished_after = None;
            }
            Note::Ended { seconds, stopped } => {
                self.job_started = None;
                self.work.sending = None;
                let from = self.work.from.take();
                // the laser only says it isn't running: a job that ran much shorter than planned was stopped there
                let short = self.job_estimate > 20.0 && seconds < self.job_estimate * 0.5;
                if stopped {
                    self.work.board = None;
                    self.toast("The job was stopped.", now);
                } else if short {
                    self.job_finished_after = Some(seconds);
                    self.work.board = None;
                    self.error("The job ended much sooner than expected, so it isn't marked as done. Check the sheet.", now);
                } else {
                    self.job_ended(seconds, true, now);
                    self.park(from);
                }
            }
            Note::NoStart => {
                self.work.sending = None;
                self.work.board = None;
                self.error("The job was sent, but the laser didn't start it. Look at the laser's own screen for a message.", now);
            }
            Note::Files(f) => {
                self.work.reading_files = false;
                self.work.files = Some(f);
            }
            Note::Bed(w, h) => self.work.bed = Some((w, h)),
            Note::Problem(p) => {
                self.work.sending = None;
                self.work.reading_files = false;
                self.error(p, now);
            }
        }
    }

    /// A job has finished on a Ruida: send the head where the Laser panel says. The controller parks it in its
    /// own way first, so this waits until the head is still.
    fn park(&mut self, from: Option<P2>) {
        let js = self.settings.job_start;
        let to = match js.finish {
            gcode::Finish::Back => from,
            gcode::Finish::Point => Some(p2(js.finish_at.0, js.finish_at.1)),
            gcode::Finish::Laser => None,
        };
        if let Some(p) = to {
            let (w, h) = (self.settings.device.width, self.settings.device.height);
            let at = self.ruida_points(&[p2(p.x.clamp(0.0, w), p.y.clamp(0.0, h))]);
            self.ruida(ruida::Do::Park(at[0], self.move_speed()));
        }
    }

    /// The job has finished by itself: say so, and move on to the next artboard (which never starts by itself).
    fn job_ended(&mut self, seconds: f64, ok: bool, now: f64) {
        self.job_finished_after = Some(seconds);
        let board = self.work.board.take();
        if std::mem::take(&mut self.work.recut) {
            self.toast("The recut is finished. The marks stay until you clear them.", now);
            return;
        }
        if let (Some(id), true) = (board, ok) {
            self.board_burned(id, now);
        } else {
            self.toast("The job is finished.", now);
        }
    }
}

/// The job's box: its corners, and back to the first.
pub fn box_of(job: &gcode::Job) -> Vec<P2> {
    let mut b = BBox::EMPTY;
    for m in job.moves.iter().filter(|m| m.power > 0.0) {
        b.add(m.from);
        b.add(m.to);
    }
    if b.is_empty() {
        return Vec::new();
    }
    let mut v = vec![b.min, p2(b.max.x, b.min.y), b.max, p2(b.min.x, b.max.y), b.min];
    v.extend(job.return_to);
    v
}

/// A line around everything the job burns, pulled tight like a rubber band, in a few straight steps.
fn around(job: &gcode::Job) -> Vec<P2> {
    let pts: Vec<P2> = job.moves.iter().filter(|m| m.power > 0.0).flat_map(|m| [m.from, m.to]).collect();
    let mut hull = hull(pts);
    if hull.len() < 3 {
        return box_of(job);
    }
    // leave out corners that hardly change the line, so the head doesn't stop every few millimeters on a curve
    let mut slack = 0.2;
    while hull.len() > 40 {
        let n = hull.len();
        let keep: Vec<P2> = (0..n).filter(|i| i % 2 == 0 || dist_to_segment(hull[*i], hull[i - 1], hull[(i + 1) % n]) > slack).map(|i| hull[i]).collect();
        if keep.len() == n {
            slack *= 2.0;
        }
        hull = keep;
    }
    hull.push(hull[0]);
    hull.extend(job.return_to);
    hull
}

/// The convex hull, counter-clockwise.
fn hull(mut p: Vec<P2>) -> Vec<P2> {
    p.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    p.dedup_by(|a, b| a.dist(*b) < 1e-6);
    if p.len() < 3 {
        return p;
    }
    let turn = |o: P2, a: P2, b: P2| (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x);
    let half = |it: &mut dyn Iterator<Item = P2>| {
        let mut h: Vec<P2> = Vec::new();
        for q in it {
            while h.len() >= 2 && turn(h[h.len() - 2], h[h.len() - 1], q) <= 1e-9 {
                h.pop();
            }
            h.push(q);
        }
        h.pop();
        h
    };
    let mut lower = half(&mut p.iter().copied());
    lower.extend(half(&mut p.iter().rev().copied()));
    lower
}
