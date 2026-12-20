//! The "Connect with SSH" window: asks for the user name, remembered per device, then opens
//! a console window with the session.

use super::widgets::*;
use super::*;
use crate::ssh;

pub struct SshAsk {
    key: RowKey,
    who: String,
    port: u16,
    user: String,
    error: String,
    /// The name field still has to take the keyboard.
    focus: bool,
}

impl App {
    /// Asks for the user name for the first picked device that takes SSH.
    pub(super) fn ask_ssh(&mut self) {
        let list = self.picked();
        if !self.ask_ssh_first(&list) {
            self.note = "No SSH server answered on the selected device".to_owned();
        }
    }

    /// Opens the window for the first device in `list` that takes SSH; false if none does.
    pub(super) fn ask_ssh_first(&mut self, list: &[Device]) -> bool {
        let Some((d, port)) = list
            .iter()
            .find_map(|d| d.ssh.filter(|_| d.active).map(|p| (d, p)))
        else {
            return false;
        };
        self.ssh = Some(SshAsk {
            key: d.key(),
            who: device::name_of(d),
            port,
            user: ssh::user_for(&self.cfg.ssh_users, &d.mac),
            error: String::new(),
            focus: true,
        });
        true
    }

    /// Opens the session; on success the name is kept for next time.
    fn connect_ssh(&mut self, w: &mut SshAsk) -> bool {
        let user = w.user.trim().to_owned();
        let (mac, ip) = w.key;
        let host = net::ip_str(ip);
        let opened = if self.s.demo {
            ssh::valid_user(&user)
                .then_some(())
                .ok_or(ssh::Failure::BadUser)
        } else {
            ssh::open(ip, w.port, &user)
        };
        if let Err(e) = opened {
            w.error = e.text().to_owned();
            return false;
        }
        ssh::remember(&mut self.cfg.ssh_users, &mac, &user);
        self.push();
        self.note = format!("SSH session to {} ({host}) opened", w.who);
        true
    }

    pub(super) fn ssh_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.ssh.take() else {
            return;
        };
        let (mut done, mut go) = (false, false);
        let frame = egui::Frame::window(&ctx.global_style())
            .fill(pal::solid())
            .inner_margin(egui::Margin::same(14));
        dialog(ctx, "Connect with SSH")
            .title_bar(false)
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(360.0);
                ui.horizontal(|ui| {
                    heading(ui, "Connect with SSH", SUBHEAD);
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        done = close_button(ui);
                    });
                });
                let port = if w.port == net::SSH_PORTS[0] {
                    String::new()
                } else {
                    format!(", port {}", w.port)
                };
                muted(ui, &format!("{} at {}{port}", w.who, net::ip_str(w.key.1)));
                ui.add_space(8.0);
                ui.label("User name");
                let field = ui.add(
                    TextEdit::singleline(&mut w.user)
                        .desired_width(f32::INFINITY)
                        .hint_text("empty: your Windows user name"),
                );
                if std::mem::take(&mut w.focus) {
                    field.request_focus();
                }
                go = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if !w.error.is_empty() {
                    ui.colored_label(pal::red(), &w.error);
                }
                muted(ui, "Kept for this device. The window that opens asks for a password unless a key is set up.");
                ui.add_space(8.0);
                // In a row, so the buttons take their own height and not the rest of the window's.
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        go |= button(ui, None, "Connect", Look::Primary).clicked();
                        done |= button(ui, None, "Cancel", Look::Secondary).clicked();
                    });
                });
            });
        if go && self.connect_ssh(&mut w) {
            done = true;
        }
        if !done {
            self.ssh = Some(w);
        }
    }
}
