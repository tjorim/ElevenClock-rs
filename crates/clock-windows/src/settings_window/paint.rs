//! The scene as drawing commands. The window replays them with Direct2D; tests
//! write them out as SVG. Equal commands mean an unchanged frame.
use super::{
    Font, Id,
    scene::{
        Area, Icon, Kind, Measure, PreviewData, Scene, TOOLTIP_PAD, Widget, field_of,
        taskbar_height,
    },
    session::dimmed,
    theme::Chrome,
    view::{Popup, View},
};
use crate::{render::scale_dip, theme::Rgb, ui::ClientRect};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Align {
    Left,
    Center,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Cmd {
    /// A filled and/or outlined rectangle. The outline is inside `rect`.
    Rect {
        rect: ClientRect,
        radius: i32,
        fill: Option<Rgb>,
        stroke: Option<(Rgb, i32)>,
    },
    Line {
        from: (i32, i32),
        to: (i32, i32),
        width: i32,
        color: Rgb,
    },
    /// Text centered vertically in `rect`; wrapped at its width, or cut with an
    /// ellipsis.
    Text {
        rect: ClientRect,
        text: String,
        font: Font,
        color: Rgb,
        align: Align,
        wrap: bool,
    },
    /// The text of an edit control, which draws itself. Only pictures show it.
    EditText {
        rect: ClientRect,
        text: String,
        font: Font,
        color: Rgb,
    },
    Clip(ClientRect),
    Unclip,
}

struct Painter<'a> {
    out: Vec<Cmd>,
    chrome: Chrome,
    measure: &'a dyn Measure,
    dpi: u32,
}
impl Painter<'_> {
    fn px(&self, dip: i32) -> i32 {
        scale_dip(dip, self.dpi)
    }
    fn hairline(&self) -> i32 {
        self.px(1).max(1)
    }
    fn fill(&mut self, rect: ClientRect, radius: i32, color: Rgb) {
        self.out.push(Cmd::Rect {
            rect,
            radius,
            fill: Some(color),
            stroke: None,
        });
    }
    fn boxed(&mut self, rect: ClientRect, radius: i32, fill: Rgb, edge: Rgb) {
        let width = self.hairline();
        self.out.push(Cmd::Rect {
            rect,
            radius,
            fill: Some(fill),
            stroke: Some((edge, width)),
        });
    }
    fn outline(&mut self, rect: ClientRect, radius: i32, color: Rgb, width: i32) {
        self.out.push(Cmd::Rect {
            rect,
            radius,
            fill: None,
            stroke: Some((color, width)),
        });
    }
    fn line(&mut self, from: (i32, i32), to: (i32, i32), width: i32, color: Rgb) {
        self.out.push(Cmd::Line {
            from,
            to,
            width,
            color,
        });
    }
    fn text(
        &mut self,
        rect: ClientRect,
        text: &str,
        font: Font,
        color: Rgb,
        align: Align,
        wrap: bool,
    ) {
        self.out.push(Cmd::Text {
            rect,
            text: text.to_owned(),
            font,
            color,
            align,
            wrap,
        });
    }
    /// A line under the access key's letter, inside text drawn at `left`, `top`.
    fn underline(&mut self, widget: &Widget, font: Font, left: i32, top: i32, color: Rgb) {
        let Some((key, _)) = widget.access else {
            return;
        };
        let found = widget
            .text
            .char_indices()
            .find(|(_, c)| c.eq_ignore_ascii_case(&key));
        let Some((at, letter)) = found else {
            return;
        };
        let before = self.measure.width(&widget.text[..at], font);
        let wide = self
            .measure
            .width(&widget.text[at..at + letter.len_utf8()], font);
        let y = top + self.measure.line(font) - self.px(2);
        self.fill(
            ClientRect::new(left + before, y, wide, self.hairline()),
            0,
            color,
        );
    }
    /// Text centered in a control.
    fn caption(&mut self, widget: &Widget, font: Font, color: Rgb, keyboard: bool) {
        self.text(widget.rect, &widget.text, font, color, Align::Center, false);
        if keyboard {
            let wide = self.measure.width(&widget.text, font);
            let left = widget.rect.left + (widget.rect.width() - wide) / 2;
            let top = widget.rect.top + (widget.rect.height() - self.measure.line(font)) / 2;
            self.underline(widget, font, left, top, color);
        }
    }
    fn chevron(&mut self, x: i32, y: i32, color: Rgb) {
        let (w, h, stroke) = (self.px(4), self.px(2), self.hairline());
        self.line((x - w, y - h), (x, y + h), stroke, color);
        self.line((x, y + h), (x + w, y - h), stroke, color);
    }
    fn icon(&mut self, icon: Icon, left: i32, top: i32, color: Rgb) {
        // Drawn on a 16 by 16 grid, in tenths.
        let dpi = self.dpi;
        let at = |x: i32, y: i32| (left + scale_dip(x, dpi) / 10, top + scale_dip(y, dpi) / 10);
        let rect = |x: i32, y: i32, w: i32, h: i32| {
            let (l, t) = at(x, y);
            let (r, b) = at(x + w, y + h);
            ClientRect {
                left: l,
                top: t,
                right: r,
                bottom: b,
            }
        };
        let stroke = self.px(13) / 10;
        let stroke = stroke.max(1);
        let mut lines: Vec<[i32; 4]> = Vec::new();
        let mut rings: Vec<(ClientRect, i32)> = Vec::new();
        match icon {
            Icon::Program => {
                for [x, y] in [[25, 25], [90, 25], [25, 90], [90, 90]] {
                    rings.push((rect(x, y, 45, 45), self.px(2)));
                }
            }
            Icon::Clock => {
                rings.push((rect(20, 20, 120, 120), self.px(6)));
                lines.extend([[80, 45, 80, 80], [80, 80, 105, 95]]);
            }
            Icon::Position => {
                rings.push((rect(20, 30, 120, 100), self.px(2)));
                lines.extend([[20, 105, 140, 105], [105, 105, 105, 130]]);
            }
            Icon::Calendar => {
                rings.push((rect(25, 30, 110, 105), self.px(2)));
                lines.extend([[25, 65, 135, 65], [55, 18, 55, 40], [105, 18, 105, 40]]);
            }
            Icon::General => {
                lines.extend([[20, 50, 90, 50], [130, 50, 140, 50]]);
                lines.extend([[20, 110, 30, 110], [70, 110, 140, 110]]);
                rings.push((rect(92, 32, 36, 36), self.px(2)));
                rings.push((rect(32, 92, 36, 36), self.px(2)));
            }
            Icon::Support => {
                rings.push((rect(20, 20, 120, 120), self.px(6)));
                lines.extend([[80, 73, 80, 109], [80, 48, 80, 56]]);
            }
        }
        for (rect, radius) in rings {
            self.outline(rect, radius, color, stroke);
        }
        for [x0, y0, x1, y1] in lines {
            let (from, to) = (at(x0, y0), at(x1, y1));
            self.line(from, to, stroke, color);
        }
    }

    fn widget(&mut self, scene: &Scene, widget: &Widget, view: &View) {
        let c = self.chrome;
        let r = widget.rect;
        let hover = widget.enabled && view.hover == Some(widget.id);
        let pressed = widget.enabled && view.pressed == Some(widget.id) && hover;
        let text = if widget.enabled { c.text } else { c.disabled };
        let edge = if widget.enabled {
            c.control_edge
        } else {
            c.disabled
        };
        // A control under the pointer or the button.
        let face = if pressed {
            c.window
        } else if hover {
            c.hover
        } else {
            c.control
        };
        let small = self.px(4);
        match &widget.kind {
            Kind::Card => self.boxed(r, self.px(6), c.card, c.line),
            Kind::Heading if widget.id == Id::GuideTitle => {
                self.text(r, &widget.text, Font::Title, c.text, Align::Left, true);
            }
            Kind::Heading => self.text(r, &widget.text, Font::Heading, c.text, Align::Left, false),
            Kind::Text { font, dim } => {
                let color = if *dim { c.dim } else { c.text };
                self.text(r, &widget.text, *font, color, Align::Left, true);
                if view.keyboard {
                    self.underline(widget, *font, r.left, r.top, color);
                }
            }
            Kind::Message { error } => {
                let color = if *error { c.error } else { c.text };
                self.text(r, &widget.text, Font::Small, color, Align::Left, true);
            }
            Kind::Progress { at, of } => {
                let radius = r.height() / 2;
                self.fill(r, radius, c.line);
                let done = r.width() * i32::from(*at) / i32::from((*of).max(1));
                self.fill(
                    ClientRect::new(r.left, r.top, done, r.height()),
                    radius,
                    c.accent,
                );
            }
            Kind::BarPicture {
                background,
                color,
                stripe,
            } => self.bar_picture(r, &widget.text, [*background, *color, *stripe]),
            Kind::Status => self.text(r, &widget.text, Font::Small, c.text, Align::Left, true),
            Kind::NavItem(icon) => {
                let color = self.chosen(widget, hover, self.px(9));
                let size = self.px(16);
                self.icon(
                    *icon,
                    r.left + self.px(12),
                    r.top + (r.height() - size) / 2,
                    color,
                );
                let label = ClientRect {
                    left: r.left + self.px(38),
                    ..r
                };
                self.text(label, &widget.text, Font::Body, color, Align::Left, false);
            }
            Kind::Link => {
                if hover {
                    if c.high_contrast {
                        self.outline(r, small + 1, c.accent, self.hairline());
                    } else {
                        self.fill(r, small + 1, c.hover);
                    }
                }
                let label = ClientRect {
                    left: r.left + self.px(12),
                    ..r
                };
                self.text(label, &widget.text, Font::Body, c.dim, Align::Left, false);
                if view.keyboard {
                    let top = r.top + (r.height() - self.measure.line(Font::Body)) / 2;
                    self.underline(widget, Font::Body, label.left, top, c.dim);
                }
            }
            Kind::Button => {
                self.boxed(r, small, face, edge);
                self.caption(widget, Font::Body, text, view.keyboard);
            }
            Kind::Entry { detail } => {
                let text = self.chosen(widget, hover, self.px(8));
                let (pad, gap) = (self.px(12), self.px(10));
                let inner = r.width() - pad * 2;
                // A long name leaves some room for what it is about.
                let most = if detail.is_empty() {
                    inner
                } else {
                    inner * 3 / 5
                };
                let wide = self.measure.width(&widget.text, Font::Body).min(most);
                let name = ClientRect::new(r.left + pad, r.top, wide + 1, r.height());
                self.text(name, &widget.text, Font::Body, text, Align::Left, false);
                let left = name.left + wide + gap;
                let rest = ClientRect::new(left, r.top, r.right - pad - left, r.height());
                let dim = if c.high_contrast { text } else { c.dim };
                self.text(rest, detail, Font::Small, dim, Align::Left, false);
            }
            Kind::Primary => {
                let outline = if hover { c.text } else { c.accent };
                self.boxed(r, small, c.accent, outline);
                self.caption(widget, Font::Body, c.on_accent, view.keyboard);
            }
            Kind::Chip => {
                self.boxed(r, r.height() / 2, face, edge);
                self.caption(widget, Font::Small, text, false);
            }
            Kind::DropDown => {
                let chip = widget.id == Id::More;
                let radius = if chip { r.height() / 2 } else { small };
                self.boxed(r, radius, face, edge);
                if !chip {
                    self.under(r, small, widget.enabled);
                }
                let font = if chip { Font::Small } else { Font::Body };
                let label = ClientRect {
                    left: r.left + self.px(if chip { 11 } else { 10 }),
                    right: r.right - self.px(24),
                    ..r
                };
                self.text(label, &widget.text, font, text, Align::Left, false);
                self.chevron(r.right - self.px(14), (r.top + r.bottom) / 2, text);
            }
            Kind::Check => {
                let size = self.px(18);
                let mark = ClientRect::new(r.left, r.top + (r.height() - size) / 2, size, size);
                if widget.on {
                    let fill = if widget.enabled { c.accent } else { c.disabled };
                    self.fill(mark, small, fill);
                    let stroke = self.px(2);
                    let (x, y) = (mark.left, mark.top);
                    let at = |dx: i32, dy: i32| {
                        (x + scale_dip(dx, self.dpi), y + scale_dip(dy, self.dpi))
                    };
                    let (a, b, end) = (at(4, 9), at(8, 13), at(14, 5));
                    self.line(a, b, stroke, c.on_accent);
                    self.line(b, end, stroke, c.on_accent);
                } else {
                    let edge = if widget.enabled {
                        c.control_under
                    } else {
                        c.disabled
                    };
                    self.boxed(mark, small, if hover { c.hover } else { c.control }, edge);
                }
                let label = ClientRect {
                    left: mark.right + self.px(8),
                    right: r.right + self.px(4),
                    ..r
                };
                self.text(label, &widget.text, Font::Body, text, Align::Left, false);
                if view.keyboard {
                    let top = r.top + (r.height() - self.measure.line(Font::Body)) / 2;
                    self.underline(widget, Font::Body, label.left, top, text);
                }
            }
            Kind::Switch => {
                let height = self.px(20);
                let track =
                    ClientRect::new(r.left, r.top + (r.height() - height) / 2, r.width(), height);
                let knob = self.px(12);
                let inset = self.px(4);
                let (fill, edge, dot) = match (widget.on, widget.enabled) {
                    (true, true) => (c.accent, c.accent, c.on_accent),
                    (true, false) => (c.disabled, c.disabled, c.card),
                    (false, true) => (if hover { c.hover } else { c.card }, c.control_under, c.dim),
                    (false, false) => (c.card, c.disabled, c.disabled),
                };
                self.boxed(track, height / 2, fill, edge);
                let left = if widget.on {
                    track.right - inset - knob
                } else {
                    track.left + inset
                };
                self.fill(
                    ClientRect::new(left, track.top + (height - knob) / 2, knob, knob),
                    knob / 2,
                    dot,
                );
            }
            Kind::Segment => {
                let (fill, edge, color) = match (widget.on, widget.enabled) {
                    (true, true) => (c.accent, c.accent, c.on_accent),
                    (true, false) => (c.disabled, c.disabled, c.card),
                    (false, _) => (face, edge, text),
                };
                // A gap between neighbours, so that no outline covers another.
                let gap = self.px(1);
                let face = ClientRect {
                    left: r.left + gap,
                    right: r.right - gap,
                    ..r
                };
                self.boxed(face, small, fill, edge);
                self.caption(widget, Font::Body, color, false);
            }
            Kind::Swatch(color) => self.boxed(r, small, *color, c.control_under),
            Kind::Edit { multiline } => {
                let fill = if widget.enabled { c.control } else { c.window };
                self.boxed(r, small, fill, edge);
                let focused = view.focus == widget.id;
                if focused {
                    let thick = self.px(2);
                    self.fill(
                        ClientRect::new(
                            r.left + small / 2,
                            r.bottom - thick,
                            r.width() - small,
                            thick,
                        ),
                        0,
                        c.accent,
                    );
                } else {
                    self.under(r, small, widget.enabled);
                }
                let font = if field_of(widget.id).is_some_and(|field| field.mono) {
                    Font::Mono
                } else {
                    Font::Body
                };
                let inner = edit_rect(r, *multiline, self.measure.line(font), self.dpi);
                self.out.push(Cmd::EditText {
                    rect: inner,
                    text: widget.text.clone(),
                    font,
                    color: text,
                });
            }
            Kind::Step { up } => {
                if hover {
                    self.boxed(r, small / 2, face, edge);
                }
                let (x, y) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
                let (w, h, stroke) = (self.px(4), self.px(2), self.hairline());
                let tip = if *up { y - h } else { y + h };
                let base = if *up { y + h } else { y - h };
                self.line((x - w, base), (x, tip), stroke, text);
                self.line((x, tip), (x + w, base), stroke, text);
            }
            Kind::Preview => {
                let _ = scene;
            }
        }
    }

    /// A bar with `line` on it and a caret after that, over the preview's wallpaper.
    fn bar_picture(&mut self, r: ClientRect, line: &str, colors: [Rgb; 3]) {
        let c = self.chrome;
        let [background, color, stripe] = colors;
        if c.high_contrast {
            self.boxed(r, self.px(6), c.window, c.line);
        } else {
            let desk = if c.dark {
                Rgb::new(0x20, 0x3b, 0x58)
            } else {
                Rgb::new(0x5a, 0x8a, 0xb8)
            };
            self.fill(r, self.px(6), desk);
        }
        let (wide, tall) = (self.px(340).min(r.width() - self.px(32)), self.px(32));
        let left = r.left + (r.width() - wide) / 2;
        let bar = ClientRect::new(left, r.top + (r.height() - tall) / 2, wide, tall);
        self.fill(bar, 0, background);
        self.fill(ClientRect::new(left, bar.top, self.px(5), tall), 0, stripe);
        let text = ClientRect {
            left: left + self.px(15),
            right: bar.right - self.px(8),
            ..bar
        };
        self.text(text, line, Font::Body, color, Align::Left, false);
        let caret = text.left + self.measure.width(line, Font::Body) + self.px(1);
        if caret < text.right {
            let high = self.measure.line(Font::Body);
            let top = bar.top + (tall - high) / 2;
            self.fill(ClientRect::new(caret, top, self.hairline(), high), 0, color);
        }
    }

    /// The stronger lower edge of a field.
    fn under(&mut self, r: ClientRect, radius: i32, enabled: bool) {
        let color = if enabled {
            self.chrome.control_under
        } else {
            self.chrome.disabled
        };
        let thick = self.hairline();
        self.fill(
            ClientRect::new(
                r.left + radius / 2,
                r.bottom - thick,
                r.width() - radius,
                thick,
            ),
            0,
            color,
        );
    }

    fn focus_ring(&mut self, widget: &Widget) {
        // An edit shows its own: the accent line.
        let radius = match widget.kind {
            Kind::Chip => widget.rect.height() / 2,
            Kind::DropDown if widget.id == Id::More => widget.rect.height() / 2,
            _ => self.px(5),
        };
        let by = match widget.kind {
            Kind::NavItem(_) | Kind::Entry { .. } | Kind::Link => 0,
            _ => self.px(3),
        };
        self.outline(
            widget.rect.inset(-by),
            radius + by,
            self.chrome.focus,
            self.px(2),
        );
    }
}

/// Where the edit control sits inside its frame.
pub fn edit_rect(frame: ClientRect, multiline: bool, line: i32, dpi: u32) -> ClientRect {
    let side = scale_dip(9, dpi);
    if multiline {
        ClientRect {
            left: frame.left + side,
            top: frame.top + scale_dip(8, dpi),
            right: frame.right - side,
            bottom: frame.bottom - scale_dip(7, dpi),
        }
    } else {
        ClientRect::new(
            frame.left + side,
            frame.top + (frame.height() - line) / 2,
            frame.width() - side * 2,
            line,
        )
    }
}

/// Draw the window. The preview's clock is drawn by the clock's own code, in a
/// window of its own at `scene.clock`.
pub fn paint(
    scene: &Scene,
    view: &View,
    chrome: Chrome,
    preview: &PreviewData,
    measure: &dyn Measure,
) -> Vec<Cmd> {
    let mut p = Painter {
        out: Vec::new(),
        chrome,
        measure,
        dpi: scene.dpi,
    };
    let (width, height) = scene.size;
    p.fill(ClientRect::new(0, 0, width, height), 0, chrome.window);
    // The preview strip first, so that the footer covers a scrolled one.
    for area in [Area::Page, Area::List, Area::Fixed] {
        let clip = scene.pane(area).map(|pane| pane.viewport);
        if let Some(viewport) = clip {
            p.out.push(Cmd::Clip(viewport));
        }
        for widget in scene
            .widgets
            .iter()
            .filter(|w| w.area == area && scene.visible(w).is_some())
        {
            if widget.id == Id::Preview {
                p.preview(scene, widget, preview);
                // Only while it is worked on, so that the strip stays calm.
                if view.focus == Id::TooltipFormat {
                    p.tooltip(scene, preview);
                }
            } else {
                p.widget(scene, widget, view);
            }
            if view.keyboard
                && view.focus == widget.id
                && view.popup.is_none()
                && !matches!(widget.kind, Kind::Edit { .. })
            {
                p.focus_ring(widget);
            }
        }
        if clip.is_some() {
            p.out.push(Cmd::Unclip);
        }
    }
    for area in [Area::Page, Area::List] {
        if let Some((_, thumb)) = scene.scrollbar(area) {
            p.fill(thumb, thumb.width() / 2, chrome.control_under);
        }
    }
    let line = p.hairline();
    p.fill(
        ClientRect::new(0, scene.page.viewport.bottom, width, line),
        0,
        chrome.line,
    );
    p.out
}

impl Painter<'_> {
    /// Something out of a list, of which one is chosen. Returns the color of its text.
    fn chosen(&mut self, widget: &Widget, hover: bool, inset: i32) -> Rgb {
        let (c, r, small) = (self.chrome, widget.rect, self.px(4));
        let color = if widget.on { c.selected_text } else { c.text };
        if widget.on {
            self.fill(r, small + 1, c.selected);
            let bar = if c.high_contrast { color } else { c.accent };
            self.fill(
                ClientRect::new(r.left, r.top + inset, self.px(3), r.height() - inset * 2),
                self.px(1),
                bar,
            );
        } else if hover {
            if c.high_contrast {
                self.outline(r, small + 1, c.accent, self.hairline());
            } else {
                self.fill(r, small + 1, c.hover);
            }
        }
        color
    }
}

impl Painter<'_> {
    /// A strip of desktop and taskbar. The clock itself is not drawn here.
    fn preview(&mut self, scene: &Scene, widget: &Widget, data: &PreviewData) {
        let c = self.chrome;
        let r = widget.rect;
        let radius = self.px(6);
        let taskbar = taskbar_height(self.dpi).min(r.height());
        let desk = ClientRect {
            bottom: r.bottom - taskbar,
            ..r
        };
        if c.high_contrast {
            self.boxed(r, radius, c.window, c.line);
            self.fill(
                ClientRect::new(r.left, desk.bottom, r.width(), self.hairline()),
                0,
                c.line,
            );
        } else {
            // A plain wallpaper, shaded from left to right.
            let (from, to) = if c.dark {
                (Rgb::new(0x14, 0x2b, 0x47), Rgb::new(0x2e, 0x4d, 0x6b))
            } else {
                (Rgb::new(0x3b, 0x6e, 0xa8), Rgb::new(0x7a, 0xa6, 0xc9))
            };
            self.fill(r, radius, data.taskbar);
            // The rounded top corners in the end colors, square below them, and
            // the shading in between.
            for (left, color) in [(desk.left, from), (desk.right - radius * 2, to)] {
                let end = ClientRect::new(left, desk.top, radius * 2, desk.height());
                self.fill(end, radius, color);
                self.fill(
                    ClientRect {
                        top: desk.top + radius,
                        ..end
                    },
                    0,
                    color,
                );
            }
            let (start, span) = (desk.left + radius, desk.width() - radius * 2);
            let bands = 48;
            for band in 0..bands {
                let mix = |a: u8, b: u8| {
                    (i32::from(a) + (i32::from(b) - i32::from(a)) * band / (bands - 1)) as u8
                };
                self.fill(
                    ClientRect {
                        left: start + span * band / bands,
                        right: start + span * (band + 1) / bands,
                        ..desk
                    },
                    0,
                    Rgb::new(mix(from.r, to.r), mix(from.g, to.g), mix(from.b, to.b)),
                );
            }
            self.outline(r, radius, c.line, self.hairline());
        }
        // Four places for apps, left of whatever is at the right.
        let (size, gap) = (self.px(20), self.px(10));
        let apps = size * 4 + gap * 3;
        // Between a clock at the left and whatever is at the right.
        let mut x = r.left + (r.width() - apps) / 2;
        let (mut from, mut taken) = (r.left, scene.tray.left - gap);
        for clock in std::iter::once(scene.clock).chain(scene.second_clock) {
            if clock.left + clock.right < r.left + r.right {
                from = from.max(clock.right + gap);
            } else {
                taken = taken.min(clock.left - gap);
            }
        }
        x = x.min(taken - apps).max(from);
        let y = r.bottom - taskbar + (taskbar - size) / 2;
        for _ in 0..4 {
            // Where a clock leaves no room, fewer apps.
            if x + size <= taken {
                if c.high_contrast {
                    self.outline(
                        ClientRect::new(x, y, size, size),
                        self.px(4),
                        c.line,
                        self.hairline(),
                    );
                } else {
                    let mix = |a: u8, b: u8| ((u16::from(a) + u16::from(b)) / 2) as u8;
                    let color = Rgb::new(
                        mix(data.taskbar.r, c.accent.r),
                        mix(data.taskbar.g, c.accent.g),
                        mix(data.taskbar.b, c.accent.b),
                    );
                    self.fill(ClientRect::new(x, y, size, size), self.px(4), color);
                }
            }
            x += size + gap;
        }
        self.windows_corner(scene, data);
    }

    /// The tooltip, in the colors that Windows gives it on this taskbar.
    fn tooltip(&mut self, scene: &Scene, data: &PreviewData) {
        let (Some(r), Some(tooltip)) = (scene.tooltip, &data.tooltip) else {
            return;
        };
        let c = self.chrome;
        let (back, edge, text) = if c.high_contrast {
            (c.window, c.line, c.text)
        } else if data.taskbar_text.r > 0x80 {
            (
                Rgb::new(0x2b, 0x2b, 0x2b),
                Rgb::new(0x48, 0x48, 0x48),
                Rgb::new(0xff, 0xff, 0xff),
            )
        } else {
            (
                Rgb::new(0xf9, 0xf9, 0xf9),
                Rgb::new(0xc8, 0xc8, 0xc8),
                Rgb::new(0x1b, 0x1b, 0x1b),
            )
        };
        let color = if tooltip.stale {
            dimmed(text, back)
        } else {
            text
        };
        self.boxed(r, self.px(4), back, edge);
        let (pad_x, pad_y) = (self.px(TOOLTIP_PAD.0), self.px(TOOLTIP_PAD.1));
        let inner = ClientRect {
            left: r.left + pad_x,
            top: r.top + pad_y,
            right: r.right - pad_x,
            bottom: r.bottom - pad_y,
        };
        self.text(inner, &tooltip.text, Font::Small, color, Align::Left, true);
    }

    /// The notification icons and, where the app leaves it, the Windows clock.
    fn windows_corner(&mut self, scene: &Scene, data: &PreviewData) {
        let c = self.chrome;
        let color = if c.high_contrast {
            c.text
        } else {
            data.taskbar_text
        };
        let tray = scene.tray;
        let covered = |x: i32| {
            (x >= scene.clock.left && x < scene.clock.right)
                && scene.clock.top < tray.bottom
                && scene.clock.bottom > tray.top
        };
        let dot = self.px(8);
        for index in 0..3 {
            let x = tray.left + self.px(6) + index * self.px(15);
            if !covered(x + dot / 2) {
                let y = (tray.top + tray.bottom - dot) / 2;
                self.fill(ClientRect::new(x, y, dot, dot), dot / 2, color);
            }
        }
        if let Some(r) = scene.windows_clock {
            let line = self.measure.line(Font::Small);
            let top = r.top + (r.height() - line * 2) / 2;
            for (at, text) in data.windows_clock.iter().enumerate() {
                let rect = ClientRect::new(r.left, top + line * at as i32, r.width(), line);
                self.text(rect, text, Font::Small, color, Align::Center, false);
            }
        }
    }
}

/// The height of one entry of a list, and the border around them.
pub fn list_metrics(dpi: u32) -> (i32, i32) {
    (scale_dip(30, dpi), scale_dip(4, dpi))
}

/// The open list, in the coordinates of its own window.
pub fn paint_popup(popup: &Popup, size: (i32, i32), chrome: Chrome, dpi: u32) -> Vec<Cmd> {
    let px = |dip| scale_dip(dip, dpi);
    let (row, border) = list_metrics(dpi);
    let c = chrome;
    let mut out = vec![Cmd::Rect {
        rect: ClientRect::new(0, 0, size.0, size.1),
        radius: 0,
        fill: Some(c.card),
        stroke: Some((c.control_edge, px(1).max(1))),
    }];
    let shown = popup
        .items
        .iter()
        .enumerate()
        .skip(popup.first)
        .take(popup.rows);
    for (line, (index, item)) in shown.enumerate() {
        let rect = ClientRect::new(border, border + line as i32 * row, size.0 - border * 2, row);
        let active = index == popup.active;
        let color = if active { c.selected_text } else { c.text };
        if active {
            out.push(Cmd::Rect {
                rect,
                radius: px(4),
                fill: Some(c.selected),
                stroke: None,
            });
        }
        if popup.selected == Some(index) {
            out.push(Cmd::Rect {
                rect: ClientRect::new(rect.left, rect.top + px(8), px(3), rect.height() - px(16)),
                radius: px(1),
                fill: Some(if c.high_contrast { color } else { c.accent }),
                stroke: None,
            });
        }
        out.push(Cmd::Text {
            rect: ClientRect {
                left: rect.left + px(10),
                right: rect.right - px(8),
                ..rect
            },
            text: item.clone(),
            font: Font::Body,
            color,
            align: Align::Left,
            wrap: false,
        });
    }
    // Where there is more above or below, a short bar shows how far down this is.
    if popup.items.len() > popup.rows {
        let track = size.1 - border * 2;
        let count = popup.items.len() as i32;
        let height = (track * popup.rows as i32 / count).max(px(20));
        let top = border + (track - height) * popup.first as i32 / (count - popup.rows as i32);
        out.push(Cmd::Rect {
            rect: ClientRect::new(size.0 - px(5), top, px(3), height),
            radius: px(1),
            fill: Some(c.control_under),
            stroke: None,
        });
    }
    out
}
