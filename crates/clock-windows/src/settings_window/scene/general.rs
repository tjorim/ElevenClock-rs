//! The General page: starting with Windows, template links and updates.
use super::{
    Builder, Kind, Press, button_width, buttons, close_card, message, open_card, row, switch_row,
};
use crate::{
    settings_model::{RUNNING_TEXT, StartupView, UPDATE_POLICY_TEXT},
    settings_window::{Font, Id},
    ui::ClientRect,
    update_check::UpdateAccess,
};

/// The values the General page shows.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GeneralData {
    pub startup: StartupView,
    /// How the last change of the startup entry went.
    pub startup_feedback: String,
    /// The words for the registration of template links.
    pub links: String,
    pub links_on: bool,
    pub links_can_change: bool,
    pub updates: UpdateAccess,
    pub check_automatically: bool,
    /// The containing program has a guide that can be opened again.
    pub guide: bool,
}

pub(super) fn page(b: &mut Builder<'_>, data: &GeneralData, x: i32, mut y: i32, width: i32) -> i32 {
    let pad = b.px(14);
    let inner = width - pad * 2;

    // The switch and what Windows holds are one card; it acts at once.
    let card = open_card(b, x, &mut y, width);
    let switch = b.px(40);
    let label = inner - switch - b.px(16);
    let tall = b.label(
        (x + pad, y, label),
        "Start with Windows",
        "For your Windows account only. It changes at once, without Apply.",
        Some(('S', Id::Startup)),
    );
    let widget = b.add(
        Id::Startup,
        Kind::Switch,
        ClientRect::new(x + width - pad - switch, y, switch, b.px(32)),
        "",
    );
    widget.name = "Start with Windows".into();
    widget.on = data.startup.on;
    widget.enabled = data.startup.can_toggle;
    y += tall.max(b.px(32)) + b.px(8);
    let status = b.measure.block(&data.startup.text, Font::Small, inner);
    b.add(
        Id::StartupInfo,
        Kind::Text {
            font: Font::Small,
            dim: false,
        },
        ClientRect::new(x + pad, y, inner, status),
        &data.startup.text,
    );
    y += status;
    if data.startup.can_repair {
        y += b.px(8);
        buttons(
            b,
            (x + pad, &mut y, inner),
            &[Press::new(Id::Repair, "Repair", 'e', true)],
        );
    }
    message(
        b,
        Id::StartupMessage,
        (x + pad, &mut y, inner),
        &data.startup_feedback,
        false,
    );
    close_card(b, card, &mut y);

    // Links and updates are the containing program's own business.
    if b.contained {
        if data.guide {
            let size = (button_width(b, "Open"), b.px(32));
            let place = (
                "Welcome guide",
                "The pages that you saw at the first start.",
                None,
            );
            row(b, x, &mut y, width, place, size, None, |b, x, y| {
                let rect = ClientRect::new(x, y, size.0, size.1);
                let widget = b.add(Id::OpenGuide, Kind::Button, rect, "Open");
                widget.name = "Open the welcome guide".into();
                widget.access = Some(('o', Id::OpenGuide));
            });
        }
        return y;
    }

    switch_row(
        b,
        (x, &mut y, width),
        Id::TemplateLinks,
        ("Open template links", &data.links, 'k'),
        (data.links_on, data.links_can_change),
    );

    let card = open_card(b, x, &mut y, width);
    y += b.label((x + pad, y, inner), "Updates", "", None);
    y += b.px(8);
    buttons(
        b,
        (x + pad, &mut y, inner),
        &[Press::new(Id::WhatsNew, "What\u{2019}s new", 'W', true)],
    );
    if data.updates == UpdateAccess::Policy {
        y += b.px(8);
        let tall = b.measure.block(UPDATE_POLICY_TEXT, Font::Small, inner);
        b.add(
            Id::Label(b.widgets.len() as u16),
            Kind::Text {
                font: Font::Small,
                dim: true,
            },
            ClientRect::new(x + pad, y, inner, tall),
            UPDATE_POLICY_TEXT,
        );
        y += tall;
    }
    close_card(b, card, &mut y);
    if data.updates == UpdateAccess::Available {
        switch_row(
            b,
            (x, &mut y, width),
            Id::AutoUpdate,
            ("Check for updates automatically", "", 'm'),
            (data.check_automatically, b.editable),
        );
    }

    let card = open_card(b, x, &mut y, width);
    let tall = b.measure.block(RUNNING_TEXT, Font::Small, inner);
    b.add(
        Id::Label(b.widgets.len() as u16),
        Kind::Text {
            font: Font::Small,
            dim: true,
        },
        ClientRect::new(x + pad, y, inner, tall),
        RUNNING_TEXT,
    );
    y += tall;
    close_card(b, card, &mut y);
    y
}
