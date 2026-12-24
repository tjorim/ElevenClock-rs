//! Shareable tray inventory: what discovery saw, without free text.
//!
//! UI Automation strings can carry app names and window titles, so a string is
//! passed on only when it is a known shell value or a class in the shell's own
//! `SystemTray.` namespace (a code identifier, which is how a renamed or new
//! control shows up). Anything else that matters to the clock is listed as
//! [`UNLISTED`], and the rest is only counted. Parent indices refer to the
//! filtered list.
use super::{candidate::CandidateElement, protocol::RectWire};
use serde::{Deserialize, Serialize};

pub const MAX_ELEMENTS: usize = 64;
/// Stands in for a value that exists but may not be shared.
pub const UNLISTED: &str = "(unlisted)";

const CLOCK_CLASSES: [&str; 2] = ["SystemTray.OmniButtonLeft", "SystemTray.OmniButton"];
const TRAY_NAMESPACE: &str = "SystemTray.";
const CLASSES: [&str; 3] = ["Shell_TrayWnd", "Shell_SecondaryTrayWnd", "TextBlock"];
const CLOCK_TEXT: [&str; 2] = ["TimeInnerTextBlock", "DateInnerTextBlock"];
const AUTOMATION_IDS: [&str; 5] = [
    "SystemTrayIcon",
    "ShowDesktop",
    CLOCK_TEXT[0],
    CLOCK_TEXT[1],
    "InnerTextBlock",
];

fn identifier(text: &str, limit: usize) -> bool {
    !text.is_empty() && text.len() <= limit && text.bytes().all(|b| b.is_ascii_alphanumeric())
}
fn shareable_class(class: &str) -> bool {
    CLASSES.contains(&class)
        || class
            .strip_prefix(TRAY_NAMESPACE)
            .is_some_and(|name| identifier(name, 48))
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Element {
    pub class: String,
    /// `None` when the element has no automation ID.
    pub automation_id: Option<String>,
    pub control_type: i32,
    pub parent: Option<usize>,
    pub rect: Option<RectWire>,
    pub offscreen: bool,
}

/// The first UI Automation call that failed.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FailedCall {
    pub call: String,
    pub code: i32,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    pub elements: Vec<Element>,
    /// Every element UI Automation returned.
    pub total: usize,
    /// Elements of the shell that are not in `elements`.
    pub omitted: usize,
    /// Elements owned by another process; discovery never uses them as the clock.
    pub foreign: usize,
    /// The inventory hit its size or depth limit.
    pub truncated: bool,
    /// The native child windows could not all be measured.
    pub native_incomplete: bool,
    pub failed: Option<FailedCall>,
}

impl Layout {
    /// The parent does not trust the helper to have applied the rules above.
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.elements.len() > MAX_ELEMENTS {
            return Err("oversized tray layout");
        }
        for (index, element) in self.elements.iter().enumerate() {
            if element.parent.is_some_and(|parent| parent >= index) {
                return Err("invalid tray layout parent");
            }
            let id = element.automation_id.as_deref();
            if !(element.class == UNLISTED || shareable_class(&element.class))
                || id.is_some_and(|id| id != UNLISTED && !AUTOMATION_IDS.contains(&id))
            {
                return Err("unlisted text in the tray layout");
            }
        }
        if self
            .failed
            .as_ref()
            .is_some_and(|f| !identifier(&f.call, 40))
        {
            return Err("unlisted text in the tray layout");
        }
        Ok(())
    }

    /// One line on how complete the inventory was.
    pub fn summary(&self) -> String {
        let mut text = format!(
            "{} elements, {} listed, {} other, {} from other processes",
            self.total,
            self.elements.len(),
            self.omitted,
            self.foreign
        );
        if let Some(incomplete) = self.incomplete() {
            text.push_str("; incomplete: ");
            text.push_str(&incomplete);
        }
        text
    }

    /// Why the inventory could not be trusted, if so.
    pub fn incomplete(&self) -> Option<String> {
        let mut why = Vec::new();
        if let Some(failed) = &self.failed {
            why.push(format!("{} failed ({:#010x})", failed.call, failed.code));
        }
        if self.truncated {
            why.push("size limit reached".to_owned());
        }
        if self.native_incomplete {
            why.push("child windows not measurable".to_owned());
        }
        (!why.is_empty()).then(|| why.join(", "))
    }
}

pub fn capture(elements: &[CandidateElement], shell_pid: u32) -> Layout {
    let owned = |e: &CandidateElement| u32::try_from(e.process_id) == Ok(shell_pid);
    let clock_text = |e: &CandidateElement| CLOCK_TEXT.contains(&e.automation_id.as_str());
    let mut holds_clock_text = vec![false; elements.len()];
    for element in elements.iter().filter(|e| clock_text(e)) {
        if let Some(holds) = element.parent.and_then(|i| holds_clock_text.get_mut(i)) {
            *holds = true;
        }
    }
    // What decides the clock: its text, whatever holds it, everything inside a
    // clock button and the other shell controls. Tray icons and unfamiliar tray
    // classes only fill the remaining room, so many icons cannot push out the clock.
    let in_clock = |e: &CandidateElement| {
        e.parent
            .and_then(|i| elements.get(i))
            .is_some_and(|parent| CLOCK_CLASSES.contains(&parent.class.as_str()))
    };
    let essential = |index: usize, e: &CandidateElement| {
        clock_text(e)
            || holds_clock_text[index]
            || in_clock(e)
            || CLOCK_CLASSES.contains(&e.class.as_str())
            || matches!(
                e.class.as_str(),
                "Shell_TrayWnd"
                    | "Shell_SecondaryTrayWnd"
                    | "SystemTray.OmniButtonRight"
                    | "SystemTray.ShowDesktopButton"
            )
    };
    let wanted = elements
        .iter()
        .enumerate()
        .filter(|(i, e)| owned(e) && essential(*i, e))
        .count();
    let mut room = MAX_ELEMENTS.saturating_sub(wanted);

    let mut layout = Layout {
        total: elements.len(),
        ..Layout::default()
    };
    let mut indices = vec![None; elements.len()];
    for (index, element) in elements.iter().enumerate() {
        if !owned(element) {
            layout.foreign += 1;
            continue;
        }
        let mut keep = essential(index, element);
        if !keep
            && room > 0
            && element.class.starts_with(TRAY_NAMESPACE)
            && shareable_class(&element.class)
        {
            room -= 1;
            keep = true;
        }
        if !keep || layout.elements.len() == MAX_ELEMENTS {
            layout.omitted += 1;
            continue;
        }
        indices[index] = Some(layout.elements.len());
        let id = element.automation_id.as_str();
        layout.elements.push(Element {
            class: if shareable_class(&element.class) {
                element.class.clone()
            } else {
                UNLISTED.to_owned()
            },
            automation_id: match id {
                "" => None,
                _ if AUTOMATION_IDS.contains(&id) => Some(id.to_owned()),
                _ => Some(UNLISTED.to_owned()),
            },
            control_type: element.control_type,
            parent: element
                .parent
                .and_then(|i| indices.get(i).copied().flatten()),
            rect: element.rect.map(super::protocol::rect_to_wire),
            offscreen: element.offscreen,
        });
    }
    layout
}

#[cfg(test)]
mod tests {
    use super::*;

    fn element(parent: Option<usize>, class: &str, id: &str) -> CandidateElement {
        CandidateElement {
            parent,
            class: class.into(),
            automation_id: id.into(),
            control_type: 50000,
            process_id: 7,
            offscreen: false,
            rect: None,
        }
    }

    #[test]
    fn a_renamed_clock_is_visible_without_sharing_free_text() {
        let layout = capture(
            &[
                element(None, "Shell_TrayWnd", ""),
                element(Some(0), "SystemTray.ClockButtonV2", "SystemTrayIcon"),
                element(Some(1), "TextBlock", "TimeInnerTextBlock"),
                element(Some(0), "Contoso.Private Clock", "Private title"),
                element(Some(3), "TextBlock", "DateInnerTextBlock"),
                element(Some(0), "SystemTray.Private title", ""),
                element(Some(0), "SystemTray.OmniButton", ""),
                element(Some(6), "Image", "Private glyph"),
            ],
            7,
        );
        layout.validate().unwrap();
        let rows: Vec<_> = layout
            .elements
            .iter()
            .map(|e| (e.class.as_str(), e.automation_id.as_deref(), e.parent))
            .collect();
        assert_eq!(
            rows,
            [
                ("Shell_TrayWnd", None, None),
                ("SystemTray.ClockButtonV2", Some("SystemTrayIcon"), Some(0)),
                ("TextBlock", Some("TimeInnerTextBlock"), Some(1)),
                (UNLISTED, Some(UNLISTED), Some(0)),
                ("TextBlock", Some("DateInnerTextBlock"), Some(3)),
                ("SystemTray.OmniButton", None, Some(0)),
                (UNLISTED, Some(UNLISTED), Some(5)),
            ]
        );
        assert_eq!((layout.total, layout.omitted, layout.foreign), (8, 1, 0));
    }

    #[test]
    fn many_tray_icons_never_push_out_the_clock() {
        let mut tray = vec![element(None, "Shell_TrayWnd", "")];
        tray.extend((0..200).map(|_| element(Some(0), "SystemTray.NormalButton", "")));
        let clock = tray.len();
        tray.push(element(Some(0), "SystemTray.OmniButton", "SystemTrayIcon"));
        tray.push(element(Some(clock), "TextBlock", "TimeInnerTextBlock"));
        tray.push(element(Some(clock), "TextBlock", "DateInnerTextBlock"));
        let mut foreign = element(Some(0), "SystemTray.OmniButton", "");
        foreign.process_id = 8;
        tray.push(foreign);
        let layout = capture(&tray, 7);
        assert_eq!(layout.elements.len(), MAX_ELEMENTS);
        assert_eq!(
            layout.elements[MAX_ELEMENTS - 1].automation_id.as_deref(),
            Some("DateInnerTextBlock")
        );
        assert_eq!(layout.foreign, 1);
        assert_eq!(
            layout.total,
            layout.elements.len() + layout.omitted + layout.foreign
        );
    }

    #[test]
    fn an_incomplete_inventory_names_the_failed_call_but_never_free_text() {
        let mut layout = capture(&[], 7);
        layout.failed = Some(FailedCall {
            call: "ElementFromHandle".into(),
            code: 0x8004_0201u32 as i32,
        });
        layout.truncated = true;
        layout.validate().unwrap();
        assert_eq!(
            layout.incomplete().unwrap(),
            "ElementFromHandle failed (0x80040201), size limit reached"
        );
        layout.failed.as_mut().unwrap().call = "Private title".into();
        assert!(layout.validate().is_err());
    }
}
