//! The Support page: the status, the diagnostics report and updates.
use super::{Builder, Kind, Press, buttons, close_card, edit, message, open_card};
use crate::{
    settings_model::{CHECKING_STATUS, SHARE_WITH_IT, UPDATE_POLICY_TEXT},
    settings_window::{Font, Id},
    ui::ClientRect,
    update_check::UpdateAccess,
};

/// The values the Support page shows.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SupportData {
    pub status: String,
    pub report: String,
    /// Discovery stopped trying: only a restart starts it again.
    pub restart: bool,
    pub restart_label: String,
    /// How the last action of this page went.
    pub feedback: String,
    /// The version, marked for a managed copy.
    pub version: String,
    pub managed: bool,
    pub updates: UpdateAccess,
    pub checking: bool,
}

fn note(b: &mut Builder<'_>, (x, y, width): (i32, &mut i32, i32), text: &str) {
    let tall = b.measure.block(text, Font::Small, width);
    b.add(
        Id::Label(b.widgets.len() as u16),
        Kind::Text {
            font: Font::Small,
            dim: true,
        },
        ClientRect::new(x, *y, width, tall),
        text,
    );
    *y += tall;
}

pub(super) fn page(b: &mut Builder<'_>, data: &SupportData, x: i32, mut y: i32, width: i32) -> i32 {
    let pad = b.px(14);
    let inner = width - pad * 2;

    let card = open_card(b, x, &mut y, width);
    y += b.label(
        (x + pad, y, inner),
        "Status",
        "",
        Some(('S', Id::StatusInfo)),
    );
    y += b.px(8);
    y += edit(
        b,
        Id::StatusInfo,
        (x + pad, y, inner),
        7,
        &data.status,
        true,
    );
    y += b.px(8);
    let mut actions = vec![Press::new(Id::Refresh, "Refresh status", 'f', true)];
    if data.restart {
        actions.push(Press::new(Id::Restart, &data.restart_label, 'e', true));
    }
    actions.push(Press::new(Id::LogFolder, "Open log folder", 'l', true));
    // A program that contains the clock explains it itself.
    if !b.contained {
        actions.push(Press::new(Id::UserGuide, "User guide", 'g', true));
    }
    buttons(b, (x + pad, &mut y, inner), &actions);
    close_card(b, card, &mut y);

    let card = open_card(b, x, &mut y, width);
    y += b.label(
        (x + pad, y, inner),
        "Report text",
        "What Copy diagnostics copies. It holds no user names, paths or window titles.",
        Some(('t', Id::Report)),
    );
    y += b.px(8);
    y += edit(b, Id::Report, (x + pad, y, inner), 9, &data.report, true);
    y += b.px(8);
    let mut actions = vec![Press::new(Id::Copy, "Copy diagnostics", 'd', true)];
    if !data.managed {
        actions.push(Press::new(Id::Problem, "Report a problem", 'p', true));
    }
    buttons(b, (x + pad, &mut y, inner), &actions);
    if data.managed {
        y += b.px(8);
        note(b, (x + pad, &mut y, inner), SHARE_WITH_IT);
    }
    message(
        b,
        Id::SupportMessage,
        (x + pad, &mut y, inner),
        &data.feedback,
        false,
    );
    close_card(b, card, &mut y);

    let card = open_card(b, x, &mut y, width);
    y += b.label((x + pad, y, inner), &data.version, "", None);
    y += b.px(8);
    let available = data.updates == UpdateAccess::Available;
    let mut actions = Vec::new();
    if available {
        let label = if data.checking {
            CHECKING_STATUS
        } else {
            "Check now"
        };
        actions.push(Press::new(Id::CheckNow, label, 'n', !data.checking));
        actions.push(Press::new(Id::Releases, "GitHub Releases", 'u', true));
    }
    buttons(b, (x + pad, &mut y, inner), &actions);
    if data.updates == UpdateAccess::Policy {
        note(b, (x + pad, &mut y, inner), UPDATE_POLICY_TEXT);
    }
    close_card(b, card, &mut y);
    y
}
