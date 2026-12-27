//! A shared design: the clock, with or without the calendar. Without the calendar
//! it is the version 1 link of [`crate::template`]; with it, a version 2 link.
//! The format is documented in `docs/design/templates.md`, and
//! `site/src/scripts/template.js` is the same reader and writer for the website.
use crate::template::{
    ClockTemplate, MAX_LINK_BYTES, TemplateError, WEB_PREFIX, decode, encode, split_prefix,
};
use crate::theme::{COLOR_FIELDS, CustomTheme};
use crate::{BuiltInTheme, CalendarOptions, CalendarSpacing, CalendarView, FontColor};
use std::{collections::BTreeMap, fmt::Write};

const HIDEABLE: [&str; 3] = ["today", "selected", "weeks"];
/// The names of a version 2 link, apart from the version and the seven colors.
const FIELDS: [&str; 9] = [
    "format",
    "font",
    "view",
    "spacing",
    "hide",
    "calendar",
    "name",
    "calendar_font",
    "corner_radius",
];

/// The colors a link gives the calendar. Unlike a saved choice it never names a
/// file: your own colors travel in the link.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SharedTheme {
    FollowWindows,
    BuiltIn(BuiltInTheme),
    Custom(CustomTheme),
}

/// The calendar part of a design.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SharedCalendar {
    pub options: CalendarOptions,
    pub theme: SharedTheme,
}

/// What one share link carries. Only a design that fits in a link can be made.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SharedDesign {
    clock: ClockTemplate,
    calendar: Option<SharedCalendar>,
}

impl SharedDesign {
    /// `calendar` is `None` for a link that leaves the receiver's calendar alone.
    pub fn new(
        clock: ClockTemplate,
        calendar: Option<SharedCalendar>,
    ) -> Result<Self, TemplateError> {
        let design = Self { clock, calendar };
        // The web form is the longer of the two.
        if design.share_link().len() > MAX_LINK_BYTES {
            return Err(TemplateError::LinkTooLong);
        }
        Ok(design)
    }
    pub fn clock(&self) -> &ClockTemplate {
        &self.clock
    }
    pub fn calendar(&self) -> Option<&SharedCalendar> {
        self.calendar.as_ref()
    }
    pub fn app_link(&self) -> String {
        match &self.calendar {
            None => self.clock.app_link(),
            Some(calendar) => format!("{}v={}", crate::template::APP_PREFIX, self.query(calendar)),
        }
    }
    pub fn share_link(&self) -> String {
        match &self.calendar {
            None => self.clock.share_link(),
            Some(calendar) => format!("{WEB_PREFIX}template={}", self.query(calendar)),
        }
    }

    /// The one way to write a version 2 link, from the version number on.
    fn query(&self, calendar: &SharedCalendar) -> String {
        let options = calendar.options;
        let hidden: Vec<&str> = HIDEABLE
            .into_iter()
            .zip([
                options.hide_today,
                options.hide_selected_day,
                options.hide_week_numbers,
            ])
            .filter_map(|(name, hide)| hide.then_some(name))
            .collect();
        let theme = match &calendar.theme {
            SharedTheme::FollowWindows => "follow",
            SharedTheme::BuiltIn(theme) => theme.id(),
            SharedTheme::Custom(_) => "custom",
        };
        let mut query = format!(
            "2&format={}&font={}&view={}&spacing={}&hide={}&calendar={theme}",
            encode(self.clock.format()),
            self.clock.font_size_pt(),
            options.view.stored().unwrap_or("month"),
            options.spacing.stored().unwrap_or("comfortable"),
            hidden.join(","),
        );
        if let SharedTheme::Custom(custom) = &calendar.theme {
            // Writing to a `String` cannot fail.
            let _ = write!(query, "&name={}", encode(custom.name()));
            for (field, FontColor { r, g, b }) in COLOR_FIELDS.into_iter().zip(custom.colors()) {
                let _ = write!(query, "&{field}=%23{r:02X}{g:02X}{b:02X}");
            }
            if let Some(font) = custom.font() {
                let _ = write!(query, "&calendar_font={}", encode(font));
            }
            if let Some(radius) = custom.corner_radius() {
                let _ = write!(query, "&corner_radius={radius}");
            }
        }
        query
    }

    /// Read a version 1 or version 2 link. The app does not use this yet: see
    /// [`ClockTemplate::from_link`].
    pub fn from_link(link: &str) -> Result<Self, TemplateError> {
        if link.len() > MAX_LINK_BYTES {
            return Err(TemplateError::Invalid);
        }
        let (query, version_key) = split_prefix(link)?;
        if !query
            .split('&')
            .any(|part| part.split_once('=') == Some((version_key, "2")))
        {
            return Self::new(ClockTemplate::from_link(link)?, None);
        }
        let mut fields = BTreeMap::new();
        for part in query.split('&') {
            let (key, value) = part.split_once('=').ok_or(TemplateError::Invalid)?;
            let known = key == version_key || FIELDS.contains(&key) || COLOR_FIELDS.contains(&key);
            if !known || fields.insert(key, value).is_some() {
                return Err(TemplateError::Invalid);
            }
        }
        // Whatever is left at the end does not belong in this link.
        let mut take = |key: &str| fields.remove(key).ok_or(TemplateError::Invalid);
        take(version_key)?;
        let format = decode(take("format")?)?;
        let font = u8::try_from(number(take("font")?)?).map_err(|_| TemplateError::Invalid)?;
        // Names from fixed lists are read as written, without percent encoding.
        let view = match take("view")? {
            "month" => CalendarView::Month,
            name => CalendarView::from_stored(name).ok_or(TemplateError::Invalid)?,
        };
        let spacing = match take("spacing")? {
            "comfortable" => CalendarSpacing::Comfortable,
            name => CalendarSpacing::from_stored(name).ok_or(TemplateError::Invalid)?,
        };
        let [hide_today, hide_selected_day, hide_week_numbers] = hidden(take("hide")?)?;
        let theme = match take("calendar")? {
            "follow" => SharedTheme::FollowWindows,
            "custom" => {
                let name = decode(take("name")?)?;
                let mut colors: [String; 7] = Default::default();
                for (color, field) in colors.iter_mut().zip(COLOR_FIELDS) {
                    *color = decode(take(field)?)?;
                }
                let font = take("calendar_font").ok().map(decode).transpose()?;
                let radius = take("corner_radius").ok().map(number).transpose()?;
                let colors = colors.each_ref().map(String::as_str);
                SharedTheme::Custom(
                    CustomTheme::new(name, colors, font, radius)
                        .map_err(|_| TemplateError::Invalid)?,
                )
            }
            id => BuiltInTheme::ALL
                .into_iter()
                .find(|theme| theme.id() == id)
                .map(SharedTheme::BuiltIn)
                .ok_or(TemplateError::Invalid)?,
        };
        if !fields.is_empty() {
            return Err(TemplateError::Invalid);
        }
        let calendar = SharedCalendar {
            options: CalendarOptions {
                spacing,
                hide_today,
                hide_selected_day,
                hide_week_numbers,
                view,
            },
            theme,
        };
        Self::new(ClockTemplate::new(&format, font)?, Some(calendar))
    }
}

/// A whole number of one or two digits, without sign or leading zero.
fn number(value: &str) -> Result<u64, TemplateError> {
    let plain = matches!(value.len(), 1 | 2)
        && value.bytes().all(|byte| byte.is_ascii_digit())
        && (value == "0" || !value.starts_with('0'));
    if !plain {
        return Err(TemplateError::Invalid);
    }
    value.parse().map_err(|_| TemplateError::Invalid)
}

/// Which of [`HIDEABLE`] are named. Each at most once, in that order.
fn hidden(value: &str) -> Result<[bool; 3], TemplateError> {
    let mut named = value.split(',').filter(|_| !value.is_empty()).peekable();
    let hidden = HIDEABLE.map(|name| named.next_if_eq(&name).is_some());
    match named.next() {
        None => Ok(hidden),
        Some(_) => Err(TemplateError::Invalid),
    }
}

#[cfg(test)]
mod tests;
