//! The device list: rows, column headings and the menu of each.

use super::*;

impl App {
    pub(super) fn table(&mut self, ui: &mut Ui, cmds: &mut Vec<Cmd>) {
        let z = Sizes::of(&self.cfg);
        let font = body(z.step);
        if self.auto_size {
            self.auto_size = false;
            for k in 0..self.cfg.columns.len() {
                self.fit(ui, k, &font);
            }
            self.push();
        }
        let shown: Vec<usize> = (0..self.cfg.columns.len())
            .filter(|i| self.cfg.columns[*i].shown)
            .collect();
        let total: f32 = shown
            .iter()
            .map(|i| self.cfg.columns[*i].width * z.wide)
            .sum();
        let full = ui.available_rect_before_wrap();
        let head = Rect::from_min_size(full.min, vec2(full.width(), z.head));
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        ui.allocate_rect(head, Sense::hover());

        let focused = ui.input(|i| i.viewport().focused.unwrap_or(true));
        let n = self.rows.len();
        let mut clicked: Option<(usize, Modifiers)> = None;
        let mut context: Option<usize> = None;
        let mut opened: Option<usize> = None;
        let mut starred: Option<usize> = None;
        let mut empty_click = false;
        let cursor = self.index(self.cursor);
        let scroll_to = std::mem::take(&mut self.scroll_to_cursor);
        let out = ScrollArea::both()
            .auto_shrink(false)
            .id_salt("devices")
            .show_viewport(ui, |ui, view| {
                let width = total.max(view.width());
                ui.set_width(width);
                ui.set_height((n as f32 * z.row).max(view.height()));
                let origin = ui.min_rect().min;
                let rect_of = |i: usize| {
                    Rect::from_min_size(
                        pos2(origin.x, origin.y + i as f32 * z.row),
                        vec2(width, z.row),
                    )
                };
                let visible_rect = view.translate(origin.to_vec2());
                let bg = ui.interact(
                    visible_rect,
                    ui.scope_id().with("background"),
                    Sense::click(),
                );
                empty_click = bg.clicked();
                let first = (view.min.y / z.row).floor().max(0.0) as usize;
                let last = ((view.max.y / z.row).ceil().max(0.0) as usize).min(n);
                for i in first..last {
                    let row = &self.rows[i];
                    let r = rect_of(i);
                    let picked = self.selected.contains(&row.dev.key());
                    let resp = ui.interact(r, ui.scope_id().with(row.dev.key()), Sense::click());
                    resp.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::Role::Row,
                            true,
                            picked,
                            row.cells.join(", "),
                        )
                    });
                    let painter = ui.painter();
                    let fill = if picked {
                        pal::accent_soft()
                    } else if resp.contains_pointer() {
                        pal::row_hover()
                    } else if self.cfg.shade_rows && i % 2 == 1 {
                        pal::row_striped()
                    } else {
                        Color32::TRANSPARENT
                    };
                    let slab = Rect::from_x_y_ranges(
                        visible_rect.x_range(),
                        r.shrink2(vec2(0.0, 1.0)).y_range(),
                    );
                    painter.rect_filled(slab, R_WIDGET, fill);
                    if picked || (cursor == Some(i) && focused) {
                        painter.rect_stroke(
                            slab,
                            R_WIDGET,
                            Stroke::new(1.0, pal::accent_edge()),
                            StrokeKind::Inside,
                        );
                    }
                    let mut x = r.min.x;
                    for (k, ci) in shown.iter().enumerate() {
                        let c = &self.cfg.columns[*ci];
                        let cell =
                            Rect::from_min_size(pos2(x, r.min.y), vec2(c.width * z.wide, z.row));
                        x += c.width * z.wide;
                        if cell.max.x < visible_rect.min.x || cell.min.x > visible_rect.max.x {
                            continue;
                        }
                        let mut left = 7.0;
                        if k == 0 {
                            tile(
                                painter,
                                Rect::from_center_size(
                                    pos2(cell.min.x + 8.0 + z.tile / 2.0, cell.center().y),
                                    Vec2::splat(z.tile),
                                ),
                                &row.dev,
                            );
                            left = z.first;
                            if let Some(p) = &row.dev.problem {
                                let spot = Rect::from_min_size(
                                    pos2(cell.min.x + 8.0, cell.center().y - z.tile / 2.0),
                                    Vec2::splat(z.tile),
                                );
                                if ui.rect_contains_pointer(spot) {
                                    resp.clone().on_hover_text_at_pointer(format!(
                                        "{}\n{}",
                                        p.kind.title(),
                                        p.text
                                    ));
                                }
                            }
                            let on = store::watches(&self.cfg.watch, &row.dev);
                            let spot = Rect::from_center_size(
                                pos2(
                                    cell.min.x + 8.0 + z.tile + 11.0 + z.star / 2.0,
                                    cell.center().y,
                                ),
                                Vec2::splat(z.star + 8.0),
                            );
                            let tip = if on {
                                "Monitored; click to stop"
                            } else {
                                "Monitor this device"
                            };
                            let hit = ui.interact(
                                spot,
                                ui.scope_id().with((row.dev.key(), "star")),
                                Sense::CLICK,
                            );
                            hit.widget_info(|| {
                                egui::WidgetInfo::selected(
                                    egui::Role::CheckBox,
                                    true,
                                    on,
                                    "Monitor",
                                )
                            });
                            star(painter, spot.center(), z.star, on, hit.hovered());
                            if hit.on_hover_text(tip).clicked() {
                                starred = Some(i);
                            }
                        }
                        let over = resp.hovered()
                            && ui
                                .input(|s| s.pointer.hover_pos())
                                .is_some_and(|p| cell.contains(p));
                        if over
                            && matches!(c.col, Col::Ping | Col::Reliability | Col::History)
                            && !row.dev.history.is_empty()
                        {
                            resp.clone()
                                .on_hover_text_at_pointer(connection_text(&row.dev));
                        }
                        if over
                            && c.col == Col::Info
                            && self.show == Show::Problems
                            && let Some(p) = &row.dev.problem
                        {
                            resp.clone().on_hover_text_at_pointer(&p.text);
                        }
                        if c.col == Col::Tags {
                            let faded = !row.dev.active;
                            tags::chips(
                                painter,
                                cell,
                                left,
                                &self.cfg.tags,
                                &row.dev.tags,
                                faded,
                                1.0,
                            );
                            if over && !row.dev.tags.is_empty() {
                                resp.clone()
                                    .on_hover_text_at_pointer(&row.cells[c.col as usize]);
                            }
                            continue;
                        }
                        if c.col == Col::History {
                            history_strip(painter, cell, &row.dev);
                            continue;
                        }
                        let color = match c.col {
                            Col::Ip if row.dev.fresh => pal::blue(),
                            _ if !row.dev.active => pal::faint(),
                            Col::Ping => ping_color(&row.dev),
                            Col::Reliability if row.dev.unstable() => pal::dark_amber(),
                            Col::Info if self.show == Show::Problems => pal::red(),
                            Col::Mac | Col::First | Col::Last | Col::Count | Col::Active => {
                                pal::muted()
                            }
                            _ => pal::text(),
                        };
                        let heavy = bold(z.step);
                        let font = if c.col == Col::Ip && row.dev.fresh {
                            &heavy
                        } else {
                            &font
                        };
                        let text = &row.cells[c.col as usize];
                        cell_text(painter, cell, left, text, font, color);
                    }
                    if self.cfg.grid_lines {
                        painter.hline(r.x_range(), r.max.y - 0.5, Stroke::new(1.0, pal::line()));
                    }
                    if resp.clicked() {
                        clicked = Some((i, ui.input(|s| s.modifiers)));
                    }
                    if resp.double_clicked() {
                        opened = Some(i);
                    }
                    if resp.secondary_clicked() {
                        context = Some(i);
                    }
                    resp.context_menu(|ui| {
                        let picked = || {
                            self.rows
                                .iter()
                                .filter(|r| self.selected.contains(&r.dev.key()))
                        };
                        let all = |c: Col| {
                            picked().all(|r| self.cfg.watch.contains(&r.cells[c as usize]))
                        };
                        let about = RowMenu {
                            active: row.dev.active,
                            mac_on: all(Col::Mac),
                            ip_on: all(Col::Ip),
                            fresh: picked().any(|r| r.dev.fresh),
                            any_new: self.counts[Show::New as usize] > 0,
                            issue: row.dev.problem.as_ref().map(|p| p.kind),
                        };
                        let macs: Vec<Mac> = picked().map(|r| r.dev.mac).collect();
                        let items = tags::menu_items(&self.cfg.tags, &macs);
                        let chosen = |m| crate::icons::chosen(&self.cfg.icons, m).map(|c| c.key);
                        // Marked only when all the picked devices have the same one.
                        let icon = macs.first().and_then(chosen);
                        let icon = icon.filter(|i| macs.iter().all(|m| chosen(m) == Some(i)));
                        row_menu(ui, &about, &items, icon, cmds)
                    });
                }
                if scroll_to && let Some(i) = cursor {
                    let r = rect_of(i);
                    ui.scroll_to_rect(
                        Rect::from_min_size(pos2(visible_rect.min.x, r.min.y), vec2(1.0, z.row)),
                        None,
                    );
                }
            });
        if n == 0 {
            let t = if self.show == Show::Watched && self.cfg.watch.is_empty() {
                "Nothing is monitored yet. Click the star next to a device."
            } else if self.show == Show::Problems && self.find.trim().is_empty() {
                "No issues found. Two devices on one address, a router that changed, risky \
                 open ports and devices that move show up here."
            } else if self.show == Show::New && self.find.trim().is_empty() {
                "No new devices. One that was never seen before shows up here until you open it \
                 or mark it as known."
            } else if self.show != Show::All || !self.find.trim().is_empty() {
                "Nothing matches."
            } else if self.s.state().scanning {
                "Looking for devices..."
            } else {
                "No devices found yet."
            };
            empty_note(ui.painter(), full, t);
        }
        // Ctrl and the wheel.
        let zoom = ui.input(|i| i.zoom_delta());
        if zoom != 1.0 && ui.rect_contains_pointer(full) {
            self.wheel += (zoom - 1.0) * 10.0;
            if self.wheel.abs() >= 1.0 {
                cmds.push(if self.wheel > 0.0 {
                    Cmd::Bigger
                } else {
                    Cmd::Smaller
                });
                self.wheel = 0.0;
            }
        }
        self.header(ui, head, &shown, out.state.clamped_offset().x, &font);

        if empty_click {
            self.selected.clear();
        }
        if let Some((i, m)) = clicked {
            self.click_row(i, m);
        }
        if let Some(i) = starred {
            let d = self.rows[i].dev.clone();
            self.toggle_watch(&d);
        }
        if let Some(i) = context
            && !self.selected.contains(&self.rows[i].dev.key())
        {
            self.select_only(i);
        }
        if let Some(i) = opened {
            self.select_only(i);
            cmds.push(Cmd::Properties);
        }
    }

    fn header(&mut self, ui: &mut Ui, head: Rect, shown: &[usize], offset: f32, font: &FontId) {
        let z = Sizes::of(&self.cfg);
        let painter = ui.painter_at(head);
        painter.hline(
            head.x_range(),
            head.max.y - 0.5,
            Stroke::new(1.0, pal::line()),
        );
        let mut x = head.min.x - offset;
        let mut cells = Vec::new();
        let mut sort = None;
        let mut moving = None;
        for ci in shown {
            let c = &self.cfg.columns[*ci];
            let r = Rect::from_min_size(pos2(x, head.min.y), vec2(c.width * z.wide, z.head));
            x += c.width * z.wide;
            let resp = ui.interact(
                r.intersect(head),
                ui.scope_id().with(("head", c.col)),
                Sense::click_and_drag(),
            );
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, c.col.title()));
            let dragging = resp.dragged() || resp.drag_stopped();
            if resp.hovered() || dragging {
                painter.rect_filled(r.shrink(3.0), R_WIDGET, pal::row_hover());
            }
            if resp.clicked() {
                sort = Some(c.col);
            }
            if dragging {
                moving = Some((*ci, resp.drag_stopped()));
            }
            let on = self.cfg.sort == c.col;
            let (f, color) = if on {
                (bold(-2.0), pal::text())
            } else {
                (body(-2.0), pal::muted())
            };
            cell_text(&painter, r, 7.0, c.col.title(), &f, color);
            if self.cfg.sort == c.col {
                let p = pos2(r.center().x, r.min.y + 5.0);
                let dy = if self.cfg.sort_desc { -2.0 } else { 2.0 };
                painter.line(
                    vec![p + vec2(-3.5, dy), p + vec2(0.0, -dy), p + vec2(3.5, dy)],
                    Stroke::new(1.2, pal::muted()),
                );
            }
            cells.push((*ci, r, resp));
        }
        let mut dirty = false;
        if let Some((ci, dropped)) = moving
            && let Some(at) = ui.ctx().pointer_interact_pos()
        {
            dirty |= self.drag_column(ui, head, &cells, ci, at, dropped);
        }
        for (ci, r, _) in &cells {
            let r = Rect::from_center_size(pos2(r.max.x, head.center().y), vec2(8.0, z.head))
                .intersect(head);
            if !r.is_positive() {
                continue;
            }
            let resp = ui
                .interact(
                    r,
                    ui.scope_id().with(("grip", self.cfg.columns[*ci].col)),
                    Sense::click_and_drag(),
                )
                .on_hover_cursor(CursorIcon::ResizeHorizontal);
            if resp.dragged() {
                let w = &mut self.cfg.columns[*ci].width;
                *w = (*w + resp.drag_delta().x / z.wide).clamp(24.0, 1200.0);
            }
            if resp.double_clicked() {
                self.fit(ui, *ci, font);
                dirty = true;
            }
            dirty |= resp.drag_stopped();
        }
        for (ci, _, resp) in &cells {
            resp.context_menu(|ui| dirty |= self.column_menu(ui, *ci, font));
        }
        if let Some(col) = sort {
            if self.cfg.sort == col {
                self.cfg.sort_desc = !self.cfg.sort_desc;
            } else {
                self.cfg.sort = col;
                self.cfg.sort_desc = false;
            }
            dirty = true;
        }
        if dirty {
            self.push();
        }
    }

    /// Shows where a dragged heading would go, and moves its column there when it is let go.
    fn drag_column(
        &mut self,
        ui: &Ui,
        head: Rect,
        cells: &[(usize, Rect, Response)],
        ci: usize,
        at: Pos2,
        dropped: bool,
    ) -> bool {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        let before = cells.iter().find(|(_, r, _)| at.x < r.center().x);
        let line_x = before.map_or_else(
            || cells.last().map_or(head.min.x, |(_, r, _)| r.max.x),
            |(_, r, _)| r.min.x,
        );
        let painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            ui.scope_id().with("dragged column"),
        ));
        let clip = painter.with_clip_rect(head.expand2(vec2(0.0, 2.0)));
        clip.vline(
            line_x.clamp(head.min.x + 1.0, head.max.x - 1.0),
            head.y_range(),
            Stroke::new(2.0, pal::accent()),
        );
        let z = Sizes::of(&self.cfg);
        let title = self.cfg.columns[ci].col.title();
        let width = (self.cfg.columns[ci].width * z.wide).clamp(60.0, 220.0);
        let ghost = Rect::from_center_size(pos2(at.x, head.center().y), vec2(width, z.head - 4.0));
        painter.rect(
            ghost,
            R_WIDGET,
            pal::alpha(pal::accent(), 40),
            Stroke::new(1.0, pal::accent()),
            StrokeKind::Inside,
        );
        cell_text(&painter, ghost, 8.0, title, &bold(-2.0), pal::text());
        if !dropped {
            return false;
        }
        let from_order = self.cfg.columns.clone();
        store::move_column(&mut self.cfg.columns, ci, before.map(|(b, _, _)| *b));
        from_order
            .iter()
            .map(|c| c.col)
            .ne(self.cfg.columns.iter().map(|c| c.col))
    }

    /// The menu of a column heading: hide it, pick the columns, fit or reset them.
    fn column_menu(&mut self, ui: &mut Ui, ci: usize, font: &FontId) -> bool {
        ui.set_min_width(220.0);
        let mut dirty = false;
        let title = self.cfg.columns[ci].col.title();
        let several = self.cfg.columns.iter().filter(|c| c.shown).count() > 1;
        if ui
            .add_enabled(several, Button::new(format!("Hide {title}")))
            .clicked()
        {
            dirty |= store::show_column(&mut self.cfg.columns, ci, false);
            ui.close();
        }
        if ui.button("Fit This Column").clicked() {
            self.fit(ui, ci, font);
            dirty = true;
            ui.close();
        }
        if ui
            .add(Button::new("Fit All Columns").shortcut_text("Ctrl+E"))
            .clicked()
        {
            self.auto_size = true;
            ui.close();
        }
        ui.separator();
        for k in 0..self.cfg.columns.len() {
            let mut on = self.cfg.columns[k].shown;
            if ui
                .checkbox(&mut on, self.cfg.columns[k].col.title())
                .changed()
            {
                dirty |= store::show_column(&mut self.cfg.columns, k, on);
            }
        }
        ui.separator();
        if ui.button("Default Columns").clicked() {
            self.cfg.columns = store::default_columns();
            dirty = true;
            ui.close();
        }
        if ui.button("Column Settings...").clicked() {
            self.open_settings(Page::List);
            widgets::mark_found(ui.ctx(), COLUMNS_TITLE);
            ui.close();
        }
        dirty
    }

    /// Makes a column as wide as its longest text.
    pub(super) fn fit(&mut self, ui: &Ui, ci: usize, font: &FontId) {
        let z = Sizes::of(&self.cfg);
        let col = self.cfg.columns[ci].col;
        if col == Col::History {
            self.cfg.columns[ci].width = col.default_width();
            return;
        }
        let measure = |t: &str| {
            ui.painter()
                .layout_no_wrap(t.to_owned(), font.clone(), pal::text())
                .size()
                .x
        };
        let first = self.cfg.columns.iter().position(|c| c.shown) == Some(ci);
        let widest = self
            .rows
            .iter()
            .map(|r| match col {
                Col::Tags => tags::chips_width(ui, &r.dev.tags),
                _ => measure(&r.cells[col as usize]),
            })
            .fold(measure(col.title()), f32::max);
        self.cfg.columns[ci].width =
            ((widest + if first { z.first + 12.0 } else { 20.0 }) / z.wide).clamp(24.0, 600.0);
    }
}

/// The sizes of the list, by text size and compactness.
#[derive(Clone, Copy)]
pub(super) struct Sizes {
    /// How far the list text is from the base size.
    step: f32,
    row: f32,
    head: f32,
    tile: f32,
    star: f32,
    /// Where the text of the first column begins, after tile and star.
    first: f32,
    /// Columns are kept as they are at the usual text size.
    wide: f32,
}

impl Sizes {
    fn of(cfg: &Config) -> Self {
        const USUAL_GAP: f32 = 28.5;
        const COMPACT_GAP: f32 = 9.0;
        let font = if cfg.compact {
            cfg.text_size - 1.0
        } else {
            cfg.text_size
        };
        let row = (font + if cfg.compact { COMPACT_GAP } else { USUAL_GAP }).round();
        let tile = if cfg.compact {
            row - 4.0
        } else {
            row * 2.0 / 3.0
        }
        .round();
        let star = font - 0.5;
        Sizes {
            step: font - cfg.text_size,
            row,
            head: (font + 20.5).round().min(row.max(26.0)),
            tile,
            star,
            first: 8.0 + tile + star + 22.0,
            wide: font / store::TEXT_SIZE,
        }
    }
}

/// The note in an empty list, wrapped so a long one stays inside the list.
fn empty_note(p: &egui::Painter, list: Rect, text: &str) {
    const SIDE_GAP: f32 = 24.0;
    const TOP: f32 = 80.0;
    /// Lines longer than this are hard to read.
    const MAX_WIDTH: f32 = 460.0;
    let mut job = egui::text::LayoutJob::simple(
        text.to_owned(),
        body(0.0),
        pal::faint(),
        (list.width() - 2.0 * SIDE_GAP).clamp(1.0, MAX_WIDTH),
    );
    job.halign = Align::Center;
    let galley = p.layout_job(job);
    p.galley(
        pos2(list.center().x, list.min.y + TOP),
        galley,
        pal::faint(),
    );
}

/// What the right-click menu of the list needs to know about the picked rows.
#[derive(Clone, Copy)]
struct RowMenu {
    active: bool,
    /// Every picked device is monitored by its MAC address.
    mac_on: bool,
    /// Every picked device is monitored by its IP address.
    ip_on: bool,
    /// Some picked device is still new.
    fresh: bool,
    /// Some device in the whole list is still new.
    any_new: bool,
    /// The issue of the right-clicked device, if it has one.
    issue: Option<crate::problems::Kind>,
}

fn row_menu(
    ui: &mut Ui,
    about: &RowMenu,
    tag_items: &[tags::TagItem],
    icon: Option<&str>,
    cmds: &mut Vec<Cmd>,
) {
    let RowMenu {
        active,
        mac_on,
        ip_on,
        fresh,
        any_new,
        issue,
    } = *about;
    ui.set_min_width(220.0);
    let mut item = |ui: &mut Ui, on: bool, text: &str, key: &str, c: Cmd| {
        let r = ui.add_enabled(on, Button::new(text).shortcut_text(key));
        if r.clicked() {
            cmds.push(c);
            ui.close();
        }
        // Where it went, so a mark can follow it.
        r.rect
    };
    item(ui, true, "Properties", "Alt+Enter", Cmd::Properties);
    let route = item(ui, true, "Trace Route (MTR)...", "", Cmd::Route);
    widgets::beta(ui.painter(), route.right_center() - vec2(6.0, 0.0));
    item(ui, active, "Open In Web Browser", "", Cmd::Browser);
    item(ui, true, "Connect With SSH", "", Cmd::Ssh);
    item(ui, true, "Wake-on-LAN", "", Cmd::Wake);
    ui.separator();
    tags::menu(ui, tag_items, cmds);
    ui.menu_button("Change Icon", |ui| {
        if let Some(key) = widgets::icon_grid(ui, icon, false) {
            cmds.push(Cmd::SetIcon(key));
            ui.close();
        }
    });
    copy_menu(ui, cmds);
    let mut item = |ui: &mut Ui, on: bool, text: &str, key: &str, c: Cmd| {
        if ui
            .add_enabled(on, Button::new(text).shortcut_text(key))
            .clicked()
        {
            cmds.push(c);
            ui.close();
        }
    };
    ui.separator();
    item(ui, true, "Save Selected Items...", "Ctrl+S", Cmd::Save);
    item(
        ui,
        true,
        "HTML Report - Selected Items",
        "",
        Cmd::ReportSelected,
    );
    ui.separator();
    item(
        ui,
        true,
        if mac_on {
            "Stop Monitoring This Device (MAC)"
        } else {
            "Monitor This Device (MAC)"
        },
        "",
        Cmd::WatchMac,
    );
    item(
        ui,
        true,
        if ip_on {
            "Stop Monitoring This IP Address"
        } else {
            "Monitor This IP Address"
        },
        "",
        Cmd::WatchIp,
    );
    ui.separator();
    item(ui, fresh, "Mark as Known", "", Cmd::Seen);
    item(ui, any_new, "Mark All New as Known", "", Cmd::AllSeen);
    if let Some(kind) = issue {
        ui.separator();
        let text = format!("Accept Issue: {}", kind.title());
        item(ui, true, &text, "", Cmd::Accept);
    }
    ui.separator();
    item(ui, !active, "Forget This Device", "", Cmd::Forget);
}

/// The Copy submenu of the list.
fn copy_menu(ui: &mut Ui, cmds: &mut Vec<Cmd>) {
    ui.menu_button("Copy", |ui| {
        ui.set_min_width(200.0);
        for (text, key, c) in [
            ("IP Address", "", Cmd::CopyIp),
            ("MAC Address", "", Cmd::CopyMac),
            ("Selected Items", "Ctrl+C", Cmd::Copy),
        ] {
            if ui.add(Button::new(text).shortcut_text(key)).clicked() {
                cmds.push(c);
                ui.close();
            }
        }
    });
}

/// One line of text in a cell, cut with "..." when it doesn't fit.
/// Returns where the text ends, so something can follow it.
fn cell_text(p: &Painter, cell: Rect, left: f32, text: &str, font: &FontId, color: Color32) -> f32 {
    let room = cell.width() - left - 5.0;
    if text.is_empty() || room < 4.0 {
        return cell.min.x + left;
    }
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font.clone(), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(room);
    let g = p.layout_job(job);
    let y = (cell.center().y - g.size().y / 2.0).round();
    let end = cell.min.x + left + g.size().x;
    p.galley(pos2(cell.min.x + left, y), g, color);
    end
}

/// One bar per scan, the newest on the right.
fn history_strip(p: &Painter, cell: Rect, d: &Device) {
    let clip = p.with_clip_rect(cell.intersect(p.clip_rect()));
    let step = (cell.width() - 18.0) / store::HISTORY as f32;
    let (right, half) = (cell.max.x - 11.0, (cell.height() / 6.0).clamp(5.0, 10.0));
    for (k, s) in d.history.iter().rev().enumerate() {
        let x = right - step * (k + 1) as f32;
        let (top, color) = if *s == Sample::Miss {
            (cell.center().y + 2.0, pal::red())
        } else {
            (cell.center().y - half, pal::green())
        };
        clip.rect_filled(
            Rect::from_min_max(pos2(x, top), pos2(x + step * 0.75, cell.center().y + half)),
            1.5,
            color,
        );
    }
}

/// By the median: single answers of a dozing Wi-Fi device say little.
fn ping_color(d: &Device) -> Color32 {
    let v = d.pings();
    match v.get(v.len() / 2) {
        Some(ms) if *ms >= 200 => pal::red(),
        Some(ms) if *ms >= 80 => pal::dark_amber(),
        _ => pal::text(),
    }
}

fn connection_text(d: &Device) -> String {
    let seen = d.history.iter().filter(|s| **s != Sample::Miss).count();
    let mut t = format!("Answered {seen} of the last {} scans", d.history.len());
    let v = d.pings();
    if v.is_empty() {
        t += "\nNo answer to ping";
    } else {
        let sum: u64 = v.iter().map(|x| *x as u64).sum();
        t += &format!(
            "\nPing: median {} ms, average {} ms, worst {} ms",
            v[v.len() / 2],
            sum / v.len() as u64,
            v[v.len() - 1]
        );
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_compact_list_shows_far_more_rows() {
        let usual = Sizes::of(&Config::default());
        let compact = Sizes::of(&Config {
            compact: true,
            ..Config::default()
        });
        assert!(compact.row * 1.8 < usual.row);
        assert_eq!(usual.wide, 1.0);
    }

    #[test]
    fn rows_and_columns_grow_with_the_text() {
        for compact in [false, true] {
            let at = |text_size| {
                Sizes::of(&Config {
                    compact,
                    text_size,
                    ..Config::default()
                })
            };
            let (small, large) = (at(*store::TEXT_SIZES.start()), at(*store::TEXT_SIZES.end()));
            assert!(small.row < large.row && small.wide < large.wide);
            assert!(
                small.row > *store::TEXT_SIZES.start()
                    && small.tile < small.row
                    && large.tile < large.row
            );
        }
    }
}
