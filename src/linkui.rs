//! The window that opens when a laser can't be connected. It stays until it's closed (or the laser is
//! connected), says what to do, and has buttons that do it. The finding out is in `crate::link`.

use crate::app::App;
use crate::link::{Fix, Found, No, Trouble};
use eframe::egui::{self, vec2, Context, RichText, Ui};
use std::net::Ipv4Addr;
use std::sync::mpsc::Receiver;

/// What came of a button.
pub enum Done {
    Allowed(Result<(), No>),
    Cable(String, Result<Ipv4Addr, String>),
    Found(Result<(Vec<Found>, usize), String>),
}

/// The window, and what it's doing.
#[derive(Default)]
pub struct Help {
    pub trouble: Option<Trouble>,
    /// What came of the last button, when it didn't solve it.
    note: Option<String>,
    /// Lasers found, to choose from.
    found: Vec<Found>,
    work: Option<(&'static str, Receiver<Done>)>,
    copied: f64,
}

impl Help {
    pub fn show(&mut self, t: Trouble) {
        (self.trouble, self.note) = (Some(t), None);
        self.found.clear();
    }
    /// Connected: nothing to help with any more.
    pub fn solved(&mut self) {
        if self.work.is_none() {
            (self.trouble, self.note) = (None, None);
        }
    }
    #[cfg(test)]
    pub fn busy(&self) -> bool {
        self.work.is_some()
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn begin(app: &mut App, what: &'static str, f: impl FnOnce() -> Done + Send + 'static) {
    let (tx, rx) = std::sync::mpsc::channel();
    app.help_link.note = None;
    app.help_link.found.clear();
    app.help_link.work = Some((what, rx));
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
}

impl App {
    /// Do what a button promises, in the background.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn link_fix(&mut self, fix: Fix) {
        if self.help_link.work.is_some() {
            return;
        }
        match fix {
            Fix::Allow(port) => begin(self, "Waiting for your password in Linux's own window…", move || Done::Allowed(crate::link::allow(&port))),
            Fix::Cable { socket, laser } => begin(self, "Setting up the cable…", move || {
                let r = crate::link::cable(&socket, laser);
                Done::Cable(socket, r)
            }),
            Fix::Find => {
                let typed = self.settings.device.ip.trim().parse().ok();
                begin(self, "Looking for the laser. This takes a few seconds…", move || Done::Found(crate::link::find(typed)))
            }
        }
    }
    #[cfg(target_arch = "wasm32")]
    pub fn link_fix(&mut self, _fix: Fix) {}

    /// Look for the laser on the network, with the window open.
    pub fn find_laser(&mut self) {
        self.help_link.show(Trouble {
            what: "Looking for your laser on the network".into(),
            todo: vec!["The laser has to be on, with its network cable plugged in.".into()],
            fixes: vec![Fix::Find],
            details: "looking for a laser".into(),
            ..Default::default()
        });
        self.link_fix(Fix::Find);
    }

    /// Once a frame: did a button finish?
    pub fn link_tick(&mut self, now: f64) {
        let Some((_, rx)) = &self.help_link.work else { return };
        let done = match rx.try_recv() {
            Ok(d) => d,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(_) => {
                self.help_link.work = None;
                return;
            }
        };
        self.help_link.work = None;
        self.link_done(done, now);
    }

    pub(crate) fn link_done(&mut self, done: Done, now: f64) {
        let note = match done {
            Done::Allowed(Ok(())) => {
                if matches!(self.settings.device.controller.family(), crate::gcode::Family::Galvo | crate::gcode::Family::Lihuiyu) {
                    self.help_link.trouble = None;
                    self.toast("Done. Press Start again. (If it still can't: unplug the laser's USB cable and plug it in again.)", now);
                } else {
                    self.connect_laser(now);
                }
                return;
            }
            Done::Allowed(Err(No::Cancelled)) => "The password window was closed, so nothing was changed.".into(),
            Done::Allowed(Err(No::Refused)) => "Linux didn't accept that. The password was wrong, or this system can't show a password window. You can try again, or do it by hand (below).".into(),
            Done::Allowed(Err(No::Failed(e))) => format!("That didn't work: {e}. You can do it by hand (below)."),
            Done::Cable(socket, Ok(_)) => {
                self.settings.device.cable = socket;
                self.save_settings(now);
                self.connect_laser(now);
                return;
            }
            Done::Cable(_, Err(e)) => format!("The cable couldn't be set up: {e}."),
            Done::Found(Ok((v, _))) if v.len() == 1 => {
                self.use_address(v[0].ip, now);
                return;
            }
            Done::Found(Ok((v, _))) if !v.is_empty() => {
                self.help_link.found = v;
                "More than one laser answered. Which one is yours? Its address is on its own screen.".into()
            }
            Done::Found(Ok((_, 0))) => "This computer isn't connected to a home network, so there was nowhere to look.".into(),
            Done::Found(Ok((_, n))) => {
                let cable = self.help_link.trouble.as_ref().is_some_and(|t| t.fixes.iter().any(|f| matches!(f, Fix::Cable { .. })));
                format!("Asked {n} addresses near this computer's own, but no Ruida laser answered. {}", if cable { "If the laser's cable goes straight into this computer, press “Set Up the Cable” instead." } else { "Check that the laser is on and its cable is in, and compare the address with the laser's own screen." })
            }
            Done::Found(Err(e)) => e,
        };
        self.help_link.note = Some(note);
    }

    /// Connect to the laser at this address from now on.
    fn use_address(&mut self, ip: Ipv4Addr, now: f64) {
        self.toast(format!("Found your laser at {ip}."), now);
        self.settings.device.ip = ip.to_string();
        self.settings.device.by_network = true;
        self.save_settings(now);
        self.connect_laser(now);
    }
}

pub fn window(ctx: &Context, app: &mut App) {
    let now = ctx.input(|i| i.time);
    app.link_tick(now);
    let Some(t) = app.help_link.trouble.clone() else { return };
    let busy = app.help_link.work.as_ref().map(|w| w.0);
    let connecting = app.laser.state.starts_with("Connecting");
    if busy.is_some() || connecting {
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
    let network = app.is_ruida() && app.settings.device.by_network;
    let (mut open, mut close, mut fix, mut again, mut choose) = (true, false, None, false, None);
    egui::Window::new("Connecting to the laser").open(&mut open).collapsible(false).resizable(false).default_width(500.0).anchor(egui::Align2::CENTER_CENTER, vec2(0.0, -20.0)).show(ctx, |ui| {
        ui.set_width(500.0);
        ui.label(RichText::new(&t.what).strong().size(15.0));
        ui.add_space(6.0);
        for s in &t.todo {
            point(ui, s);
        }
        if network {
            ui.horizontal(|ui| {
                ui.label("The laser's address:");
                let r = ui.add_enabled(busy.is_none() && !connecting, egui::TextEdit::singleline(&mut app.settings.device.ip).hint_text("192.168.1.100").desired_width(130.0));
                again |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            });
            ui.add_space(4.0);
        }
        if let Some(what) = busy.or(connecting.then_some("Connecting…")) {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(what);
            });
        } else if let Some(n) = &app.help_link.note {
            ui.label(RichText::new(n).strong().color(if ui.visuals().dark_mode { egui::Color32::from_rgb(255, 170, 90) } else { egui::Color32::from_rgb(166, 74, 0) }));
        }
        for f in &app.help_link.found {
            if ui.button(format!("Use {}", f.ip)).clicked() {
                choose = Some(f.ip);
            }
        }
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(busy.is_none() && !connecting, |ui| {
                if !cfg!(target_arch = "wasm32") {
                    for (i, f) in t.fixes.iter().enumerate() {
                        let (text, tip) = match f {
                            Fix::Allow(_) => ("Allow the USB Laser", "Asks for your computer's password once"),
                            Fix::Cable { .. } => ("Set Up the Cable", "Sets this computer's network socket so it can talk to the laser. Wi-Fi and internet stay as they are"),
                            Fix::Find => ("Find My Laser", "Asks every address on your home network whether it is a Ruida laser"),
                        };
                        let b = if i == 0 { egui::Button::new(RichText::new(text).strong().color(egui::Color32::WHITE)).fill(egui::Color32::from_rgb(36, 104, 190)) } else { egui::Button::new(text) };
                        if ui.add(b).on_hover_text(tip).clicked() {
                            fix = Some(f.clone());
                        }
                    }
                }
                again |= ui.button("Try Again").clicked();
            });
            let copied = now - app.help_link.copied < 3.0 && app.help_link.copied > 0.0;
            if ui.button(if copied { "Copied" } else { "Copy This Message" }).on_hover_text("Copies all of this, with details for someone who helps you").clicked() {
                let note = app.help_link.note.clone().map(|n| format!("\n{n}\n")).unwrap_or_default();
                ctx.copy_text(t.text() + &note);
                app.help_link.copied = now;
            }
            close |= ui.button("Close").clicked();
        });
        if let Some(c) = &t.by_hand {
            ui.add_space(4.0);
            egui::CollapsingHeader::new("Do it by hand instead").show(ui, |ui| {
                ui.label("Open the Terminal program, paste this line with Ctrl+Shift+V, press Enter, and type your password (nothing shows while you type). Then restart the computer.");
                ui.horizontal(|ui| {
                    ui.label(RichText::new(c).monospace());
                    if ui.button("Copy").clicked() {
                        ctx.copy_text(c.clone());
                    }
                });
            });
        }
    });
    if let Some(ip) = choose {
        app.use_address(ip, now);
    } else if let Some(f) = fix {
        app.link_fix(f);
    } else if again {
        app.save_settings(now);
        if app.is_ruida() && !app.laser.connected {
            app.help_link.note = None;
            app.connect_laser(now);
        } else if !app.laser.connected {
            app.help_link.trouble = None;
            app.connect_laser(now);
        }
    }
    if !open || close {
        app.help_link.trouble = None;
    }
}

/// A line with a dot in front, wrapped next to it.
fn point(ui: &mut Ui, text: &str) {
    ui.horizontal_top(|ui| {
        ui.label("•");
        ui.add(egui::Label::new(text).wrap());
    });
    ui.add_space(3.0);
}
