//! Tags on screen: the chips in the list, their menu, colours and the New Tag box.

use super::widgets::*;
use super::*;
use crate::tags::{self, Tag};

const PAD: f32 = 6.0;
const GAP: f32 = 4.0;
const R_CHIP: f32 = 5.0;

fn chip_font() -> FontId {
    FontId::monospace(pal::size() - 1.5)
}

/// The colour of a tag's text, pulled towards the usual ink so light colours stay readable.
pub(super) fn ink(color: Color32) -> Color32 {
    let pull = if pal::is_dark() { 0.2 } else { 0.45 };
    pal::mix(color, pal::text(), pull)
}

fn color_of(all: &[Tag], name: &str) -> Color32 {
    tags::position(all, name).map_or_else(pal::muted, |i| pal::hex(&all[i].color))
}

/// The colour a new tag starts with: the next of the ready ones.
pub(super) fn next_color(all: &[Tag]) -> String {
    pal::ACCENTS[all.len() % pal::ACCENTS.len()].0.to_owned()
}

fn chip(p: &Painter, left: Pos2, g: Arc<egui::Galley>, color: Color32, z: f32) -> f32 {
    let size = g.size() + vec2(2.0 * PAD, 3.0) * z;
    let r = Rect::from_min_size(pos2(left.x, (left.y - size.y / 2.0).round()), size);
    p.rect(
        r,
        R_CHIP * z,
        pal::alpha(color, 36),
        Stroke::new(1.0, pal::alpha(color, 90)),
        StrokeKind::Inside,
    );
    p.galley(r.min + vec2(PAD, 1.5) * z, g, ink(color));
    r.width()
}

/// The tags of one device side by side; "+2" stands for those there is no room for.
/// `z` is how far the map is zoomed in; 1 in the list.
pub(super) fn chips(
    p: &Painter,
    cell: Rect,
    left: f32,
    all: &[Tag],
    names: &[String],
    faded: bool,
    z: f32,
) {
    let end = cell.max.x - 5.0 * z;
    let font = chip_font();
    let font = FontId::new(font.size * z, font.family);
    let mut x = cell.min.x + left;
    let layout = |text: &str, color: Color32, room: f32| {
        let mut job =
            egui::text::LayoutJob::simple_singleline(text.to_owned(), font.clone(), color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(room);
        p.layout_job(job)
    };
    for (i, name) in names.iter().enumerate() {
        let color = if faded {
            pal::faint()
        } else {
            color_of(all, name)
        };
        let after = names.len() - i - 1;
        // Room for the count of the rest, should the next one not fit.
        let keep = if after > 0 { 30.0 * z } else { 0.0 };
        let room = end - x - 2.0 * PAD * z - keep;
        let whole = layout(name, ink(color), f32::INFINITY);
        // The first one is cut short rather than left out.
        if whole.size().x > room && (i > 0 || room < 16.0 * z) {
            let more = layout(&format!("+{}", names.len() - i), pal::muted(), 40.0 * z);
            let y = cell.center().y - more.size().y / 2.0;
            p.galley(pos2(x, y), more, pal::muted());
            return;
        }
        let g = if whole.size().x > room {
            layout(name, ink(color), room)
        } else {
            whole
        };
        x += chip(p, pos2(x, cell.center().y), g, color, z) + GAP * z;
    }
}

/// How wide the chips are when all of them show.
pub(super) fn chips_width(ui: &Ui, names: &[String]) -> f32 {
    let width = |n: &String| {
        ui.painter()
            .layout_no_wrap(n.clone(), chip_font(), pal::text())
            .size()
            .x
            + 2.0 * PAD
            + GAP
    };
    names.iter().map(width).sum()
}

/// The ready colours and any other; true when another colour was picked.
pub(super) fn color_choice(ui: &mut Ui, color: &mut String) -> (bool, bool) {
    ui.spacing_mut().item_spacing.x = 2.0;
    let c = pal::hex(color);
    let mut rgb = [c.r(), c.g(), c.b()];
    let other = ui
        .color_edit_button_srgb(&mut rgb)
        .on_hover_text("Any other colour")
        .changed();
    if other {
        *color = format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]);
    }
    let mut picked = false;
    for (ready, name) in pal::ACCENTS.iter().rev() {
        if swatch(ui, ready, name, color.eq_ignore_ascii_case(ready)) {
            *color = (*ready).to_owned();
            picked = true;
        }
    }
    (picked, other)
}

/// One tag in the right-click menu.
pub(super) struct TagItem {
    name: String,
    color: Color32,
    /// Every picked device carries it.
    on: bool,
}

pub(super) fn menu_items(all: &[Tag], macs: &[Mac]) -> Vec<TagItem> {
    all.iter()
        .map(|t| TagItem {
            name: t.name.clone(),
            color: pal::hex(&t.color),
            on: macs.iter().all(|m| tags::carries(t, m)),
        })
        .collect()
}

/// The Tags submenu of the list.
pub(super) fn menu(ui: &mut Ui, items: &[TagItem], cmds: &mut Vec<Cmd>) {
    ui.menu_button("Tags", |ui| {
        ui.set_min_width(200.0);
        for (i, item) in items.iter().enumerate() {
            let mut on = item.on;
            let text = RichText::new(&item.name)
                .font(chip_font())
                .color(ink(item.color));
            if ui.checkbox(&mut on, text).changed() {
                cmds.push(Cmd::ToggleTag(i));
                ui.close();
            }
        }
        if !items.is_empty() {
            ui.separator();
        }
        if ui
            .add(Button::new("New Tag...").shortcut_text("Ctrl+G"))
            .clicked()
        {
            cmds.push(Cmd::NewTag);
            ui.close();
        }
        if ui.button("Manage Tags...").clicked() {
            cmds.push(Cmd::ManageTags);
            ui.close();
        }
    });
}

/// The New Tag box while it is open.
pub(super) struct NewTag {
    name: String,
    color: String,
    macs: Vec<Mac>,
    /// The name field still has to get the keyboard.
    focus: bool,
}

/// A tag that is given or taken with a click: filled when the device carries it.
fn choice(ui: &mut Ui, tag: &Tag, on: bool) -> bool {
    let color = pal::hex(&tag.color);
    let (mark, text, fill, edge) = if on {
        (
            '\u{2713}',
            ink(color),
            pal::alpha(color, 50),
            pal::alpha(color, 170),
        )
    } else {
        ('+', pal::muted(), Color32::TRANSPARENT, pal::line())
    };
    let label = RichText::new(format!("{mark} {}", tag.name))
        .font(chip_font())
        .color(text);
    let button = Button::new(label).fill(fill).stroke(Stroke::new(1.0, edge));
    let hit = ui.add(button);
    hit.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, tag.name.as_str())
    });
    let tip = if on {
        "Click to take it away"
    } else {
        "Click to add it"
    };
    hit.on_hover_text(tip).clicked()
}

impl App {
    /// The tags of one device: all there are, to click on and off, and a field for a new one.
    pub(super) fn device_tags(&mut self, ui: &mut Ui, mac: &Mac, name: &mut String) {
        ui.label(RichText::new("Tags").color(pal::muted()));
        let mut picked = None;
        ui.horizontal_wrapped(|ui| {
            for (i, tag) in self.cfg.tags.iter().enumerate() {
                if choice(ui, tag, tags::carries(tag, mac)) {
                    picked = Some(i);
                }
            }
        });
        let mut add = false;
        ui.horizontal(|ui| {
            let field = ui.add(
                TextEdit::singleline(name)
                    .desired_width(190.0)
                    .char_limit(tags::NAME_LONGEST)
                    .hint_text("a new tag"),
            );
            let ready = tags::clean_name(name).is_some();
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            add = ui.add_enabled(ready, Button::new("Add tag")).clicked() || enter && ready;
        });
        if let Some(tag) = picked.and_then(|i| self.cfg.tags.get_mut(i)) {
            tags::toggle(tag, &[*mac]);
            self.push();
        }
        if add {
            let color = next_color(&self.cfg.tags);
            if let Some(at) = tags::add(&mut self.cfg.tags, name, &color) {
                tags::give(&mut self.cfg.tags[at], &[*mac]);
                name.clear();
                self.push();
            } else {
                self.note = format!("No more than {} tags", tags::MOST_TAGS);
            }
        }
    }

    /// Asks for a name and a colour for a tag of the picked devices.
    pub(super) fn ask_new_tag(&mut self) {
        let macs: Vec<Mac> = self.picked().iter().map(|d| d.mac).collect();
        if !macs.is_empty() {
            self.new_tag = Some(NewTag {
                name: String::new(),
                color: next_color(&self.cfg.tags),
                macs,
                focus: true,
            });
        }
    }

    pub(super) fn toggle_tag(&mut self, at: usize) {
        let macs: Vec<Mac> = self.picked().iter().map(|d| d.mac).collect();
        if let Some(tag) = self.cfg.tags.get_mut(at)
            && !macs.is_empty()
        {
            tags::toggle(tag, &macs);
            self.push();
        }
    }

    pub(super) fn new_tag_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut ask) = self.new_tag.take() else {
            return;
        };
        let (mut add, mut cancel) = (false, false);
        let frame = egui::Frame::window(&ctx.global_style())
            .fill(pal::solid())
            .inner_margin(egui::Margin::same(14));
        dialog(ctx, "New Tag")
            .title_bar(false)
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(330.0);
                ui.horizontal(|ui| {
                    heading(ui, "New Tag", SUBHEAD);
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        cancel = close_button(ui);
                    });
                });
                ui.add_space(8.0);
                let r = ui.add(
                    TextEdit::singleline(&mut ask.name)
                        .desired_width(f32::INFINITY)
                        .char_limit(tags::NAME_LONGEST)
                        .hint_text("such as server or iot"),
                );
                if std::mem::take(&mut ask.focus) {
                    r.request_focus();
                }
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                ui.horizontal(|ui| color_choice(ui, &mut ask.color));
                let name = tags::clean_name(&ask.name);
                if name
                    .as_ref()
                    .is_some_and(|n| tags::position(&self.cfg.tags, n).is_some())
                {
                    muted(ui, "This tag exists; it is given to the devices as it is.");
                }
                add = enter && name.is_some();
                ui.add_space(8.0);
                // In a row, so the buttons take their own height and not the rest of the window's.
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        ui.add_enabled_ui(name.is_some(), |ui| {
                            add |= button(ui, None, "Add", Look::Primary).clicked();
                        });
                        cancel |= button(ui, None, "Cancel", Look::Secondary).clicked();
                    });
                });
            });
        if add {
            if let Some(at) = tags::add(&mut self.cfg.tags, &ask.name, &ask.color) {
                tags::give(&mut self.cfg.tags[at], &ask.macs);
                self.push();
            } else {
                self.note = format!("No more than {} tags", tags::MOST_TAGS);
            }
        } else if !cancel {
            self.new_tag = Some(ask);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{PointerButton, accesskit};

    /// A widget with the tag menu as its right-click menu, driven by made-up clicks.
    struct Bench {
        ctx: egui::Context,
        items: Vec<TagItem>,
        cmds: Vec<Cmd>,
        /// The names on screen after the last frame, and where each is.
        seen: Vec<(String, Pos2)>,
    }

    impl Bench {
        fn new(tags: &[Tag], picked: &[Mac]) -> Self {
            let ctx = egui::Context::default();
            crate::ui::look(&ctx);
            ctx.enable_accesskit();
            let mut bench = Self {
                ctx,
                items: menu_items(tags, picked),
                cmds: Vec::new(),
                seen: Vec::new(),
            };
            bench.frame(Vec::new());
            bench
        }

        fn frame(&mut self, events: Vec<Event>) {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 600.0))),
                events,
                ..Default::default()
            };
            let (items, cmds) = (&self.items, &mut self.cmds);
            let mut out = self.ctx.run_ui(input, |ui| {
                let size = vec2(300.0, 40.0);
                let (_, row) = ui.allocate_exact_size(size, Sense::click());
                row.context_menu(|ui| menu(ui, items, cmds));
            });
            out.textures_delta.clear(); // nothing is drawn
            let Some(tree) = out.platform_output.accesskit_update else {
                return;
            };
            let name = |n: &accesskit::Node| n.label().or(n.value()).map(str::to_owned);
            self.seen = tree
                .nodes
                .iter()
                .filter_map(|(_, n)| {
                    let b = n.bounds()?;
                    let middle = pos2((b.x0 + b.x1) as f32 / 2.0, (b.y0 + b.y1) as f32 / 2.0);
                    Some((name(n)?, middle))
                })
                .collect();
        }

        fn click(&mut self, at: Pos2, button: PointerButton) {
            let press = |pressed| Event::PointerButton {
                pos: at,
                button,
                pressed,
                modifiers: Modifiers::NONE,
            };
            self.frame(vec![Event::PointerMoved(at)]);
            self.frame(vec![press(true)]);
            self.frame(vec![press(false)]);
            // A menu is laid out one frame and shown the next.
            self.frame(Vec::new());
            self.frame(Vec::new());
        }

        fn pick(&mut self, label: &str) {
            let found = self.seen.iter().find(|(name, _)| name.starts_with(label));
            assert!(found.is_some(), "no {label:?} among {:?}", self.seen);
            if let Some((_, at)) = found {
                self.click(*at, PointerButton::Primary);
            }
        }

        fn open_tags(tags: &[Tag], picked: &[Mac]) -> Self {
            let mut bench = Self::new(tags, picked);
            bench.click(pos2(40.0, 20.0), PointerButton::Secondary);
            bench.pick("Tags");
            bench
        }
    }

    fn two_tags() -> Vec<Tag> {
        let mut list = Vec::new();
        tags::add(&mut list, "server", "#3CCB9B");
        tags::add(&mut list, "iot", "#F2A65A");
        list
    }

    #[test]
    fn the_right_click_menu_gives_tags_and_leads_to_new_and_manage() {
        let list = two_tags();
        let mac = [[1; 6]];
        for (label, wanted) in [
            ("iot", Cmd::ToggleTag(1)),
            ("New Tag...", Cmd::NewTag),
            ("Manage Tags...", Cmd::ManageTags),
        ] {
            let mut bench = Bench::open_tags(&list, &mac);
            bench.pick(label);
            assert!(bench.cmds == [wanted], "{label}");
        }
    }
}
