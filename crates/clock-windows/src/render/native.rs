//! DirectWrite/Direct2D painting. Every object here belongs to the UI thread that
//! created it: `Renderer` and `ClockSurface` are `!Send`, matching the
//! single-threaded Direct2D factory they are built from. Nothing here is shared
//! with discovery or timer workers.
use super::{
    Extent, Fit, Overflow, PixelSize, RenderError, TextMeasurer, WorstCase, auto_fit, font_size_px,
    padding_px, plan_fit,
};
use crate::bindings::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_IGNORE, D2D1_COLOR_F, D2D1_DRAW_TEXT_OPTIONS_NONE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_PIXEL_FORMAT,
    D2D1_PRESENT_OPTIONS_NONE, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_RENDER_TARGET_USAGE_NONE,
    D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE, D2D1CreateFactory, DWRITE_CLUSTER_METRICS,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STYLE_OBLIQUE, DWRITE_FONT_WEIGHT,
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_TEXT_METRICS, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory, DXGI_FORMAT_B8G8R8A8_UNORM, GetClientRect,
    HWND, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1SolidColorBrush, IDWriteFactory, IDWriteFont,
    IDWriteFontCollection, IDWriteTextFormat, NONCLIENTMETRICSW, RECT, SPI_GETNONCLIENTMETRICS,
    SystemParametersInfoW,
};
use crate::theme::{Palette, Rgb};
use clock_core::{ClockText, FontColor, TextAlignment, TextStyle};
use std::{collections::BTreeSet, marker::PhantomData};
use windows_core::{HRESULT, Interface};
use windows_numerics::Vector2;

/// `D2DERR_RECREATE_TARGET`: the render target's device was lost or the
/// display configuration changed. Resources must be rebuilt, never reused.
pub(crate) const RECREATE_TARGET: HRESULT = HRESULT(0x8899000Cu32 as i32);
const FALLBACK_FONT: &str = "Segoe UI";
/// Layout box used only to measure a line; large enough that nothing wraps.
const MEASURE_BOX: f32 = 16_384.0;

/// Luminance step of the clock/cover divider: lighter than a dark
/// background, darker than a light one. Field-tuned; 16/255 reads as a seam.
const DIVIDER_DELTA: u8 = 64;

fn subtle_divider(background: Rgb) -> Rgb {
    let lum = (u32::from(background.r) + u32::from(background.g) + u32::from(background.b)) / 3;
    if lum >= 128 {
        Rgb::new(
            background.r.saturating_sub(DIVIDER_DELTA),
            background.g.saturating_sub(DIVIDER_DELTA),
            background.b.saturating_sub(DIVIDER_DELTA),
        )
    } else {
        Rgb::new(
            background.r.saturating_add(DIVIDER_DELTA),
            background.g.saturating_add(DIVIDER_DELTA),
            background.b.saturating_add(DIVIDER_DELTA),
        )
    }
}

pub(crate) fn native(operation: &'static str) -> impl FnOnce(windows_core::Error) -> RenderError {
    move |error| RenderError::Native {
        operation,
        code: error.code().0,
    }
}
pub(crate) fn color(rgb: Rgb) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: f32::from(rgb.r) / 255.0,
        g: f32::from(rgb.g) / 255.0,
        b: f32::from(rgb.b) / 255.0,
        a: 1.0,
    }
}
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}
fn null_terminated(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// The system UI font (message font), falling back to Segoe UI.
fn system_font_family() -> String {
    let mut metrics = NONCLIENTMETRICSW {
        cbSize: std::mem::size_of::<NONCLIENTMETRICSW>() as u32,
        ..Default::default()
    };
    // SAFETY: `metrics` is correctly sized and writable.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETNONCLIENTMETRICS as u32,
            metrics.cbSize,
            (&mut metrics as *mut NONCLIENTMETRICSW).cast(),
            0,
        )
    }
    .as_bool();
    let face = &metrics.lfMessageFont.lfFaceName;
    let length = face
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(face.len());
    if ok && length > 0 {
        String::from_utf16_lossy(&face[..length])
    } else {
        FALLBACK_FONT.into()
    }
}

fn weight_and_slant(style: TextStyle) -> (DWRITE_FONT_WEIGHT, DWRITE_FONT_STYLE) {
    let weight = if style.bold {
        DWRITE_FONT_WEIGHT_BOLD
    } else {
        DWRITE_FONT_WEIGHT_NORMAL
    };
    let slant = if style.italic {
        DWRITE_FONT_STYLE_OBLIQUE
    } else {
        DWRITE_FONT_STYLE_NORMAL
    };
    (weight, slant)
}

fn dwrite_factory() -> windows_core::Result<IDWriteFactory> {
    // SAFETY: a plain factory request with the interface's own IID.
    unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED, &IDWriteFactory::IID) }
        .and_then(|factory| factory.cast())
}

/// The installed font families, for the Settings pulldown. English names where
/// the collection has them (the names the validation matches), else the first.
pub fn font_families() -> Vec<String> {
    let Ok(factory) = dwrite_factory() else {
        return Vec::new();
    };
    // SAFETY: shared factory on this thread; every interface outlives its use.
    let mut collection: Option<IDWriteFontCollection> = None;
    let _ = unsafe { factory.GetSystemFontCollection(&mut collection, false) };
    let Some(collection) = collection else {
        return Vec::new();
    };
    let english = null_terminated("en-US");
    let mut families = Vec::new();
    for index in 0..unsafe { collection.GetFontFamilyCount() } {
        let Ok(family) = (unsafe { collection.GetFontFamily(index) }) else {
            continue;
        };
        let Ok(strings) = (unsafe { family.GetFamilyNames() }) else {
            continue;
        };
        let count = unsafe { strings.GetCount() };
        if count == 0 {
            continue;
        }
        let mut locale = 0;
        let mut exists = windows_core::BOOL(0);
        let _ = unsafe { strings.FindLocaleName(english.as_ptr(), &mut locale, &mut exists) };
        let pick = if exists.0 != 0 { locale } else { 0 };
        let mut length = 0;
        if unsafe { strings.GetStringLength(pick, &mut length) }.is_err() {
            continue;
        }
        let mut buffer = vec![0u16; length as usize + 1];
        let ok = unsafe { strings.GetString(pick, buffer.as_mut_ptr(), length + 1) }.is_ok();
        if ok {
            let name = String::from_utf16_lossy(&buffer[..length as usize]);
            if !name.is_empty() {
                families.push(name);
            }
        }
    }
    families.sort_by_cached_key(|name| name.to_lowercase());
    families.dedup();
    families
}

/// Is `family` installed? Asked of the same engine that renders: the DWrite
/// system font collection, exact and case-insensitive, no GDI charset filtering.
/// Empty names are rejected by the callers; this answers "installed or not".
pub fn font_family_exists(family: &str) -> bool {
    let wide = null_terminated(family);
    let Ok(factory) = dwrite_factory() else {
        return false;
    };
    // SAFETY: shared factory on this thread; the collection outlives the query.
    let mut collection: Option<IDWriteFontCollection> = None;
    let _ = unsafe { factory.GetSystemFontCollection(&mut collection, false) };
    let Some(collection) = collection else {
        return false;
    };
    let mut index = 0;
    let mut exists = windows_core::BOOL(0);
    // SAFETY: valid interface and out-parameters.
    unsafe { collection.FindFamilyName(wide.as_ptr(), &mut index, &mut exists) }.is_ok()
        && exists.0 != 0
}

/// Process-wide (per UI thread) factories. Drop every surface before the renderer
/// is dropped; surfaces keep their own COM references, so order is not unsafe,
/// only wasteful.
pub struct Renderer {
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    family: String,
    family_wide: Vec<u16>,
    /// `Some` when the user chose a family; overrides the system font.
    font_override: Option<String>,
    /// Bumps when the effective font changes so cached layouts are rebuilt.
    font_generation: u64,
    _ui_thread: PhantomData<*const ()>,
}
impl Renderer {
    pub fn new() -> Result<Self, RenderError> {
        // SAFETY: plain factory creation on the calling thread.
        let d2d: ID2D1Factory = unsafe {
            let mut factory = std::ptr::null_mut();
            D2D1CreateFactory(
                D2D1_FACTORY_TYPE_SINGLE_THREADED,
                &ID2D1Factory::IID,
                None,
                &mut factory,
            )
            .ok()
            .map(|()| ID2D1Factory::from_raw(factory))
        }
        .map_err(native("D2D1CreateFactory"))?;
        // SAFETY: as above.
        let dwrite = dwrite_factory().map_err(native("DWriteCreateFactory"))?;
        let family = system_font_family();
        Ok(Self {
            d2d,
            dwrite,
            family_wide: null_terminated(&family),
            family,
            font_override: None,
            font_generation: 0,
            _ui_thread: PhantomData,
        })
    }
    pub fn font_family(&self) -> &str {
        &self.family
    }
    /// Set or clear the user's family override (`None` = system font). Returns
    /// true if the effective family changed.
    pub fn set_font_family(&mut self, family: Option<&str>) -> bool {
        let override_ = family.filter(|f| !f.trim().is_empty()).map(str::to_owned);
        if override_ == self.font_override {
            return false;
        }
        self.font_override = override_;
        self.recompute_family()
    }
    /// Re-read the system font after a settings change. Returns true if it changed.
    pub fn refresh_system_font(&mut self) -> bool {
        self.recompute_family()
    }
    /// The effective family is the user's override when set, else the system's.
    fn recompute_family(&mut self) -> bool {
        let family = self
            .font_override
            .clone()
            .unwrap_or_else(system_font_family);
        if family == self.family {
            return false;
        }
        self.family_wide = null_terminated(&family);
        self.family = family;
        self.font_generation += 1;
        true
    }
    pub fn create_surface(&self, hwnd: HWND) -> ClockSurface {
        ClockSurface {
            hwnd,
            target: None,
            brush: None,
            format: None,
            verdict: None,
            painted: None,
            filled: None,
            device_generation: 0,
            _ui_thread: PhantomData,
        }
    }
    /// Would `current` and every worst-case line fit a slot of `region` at `dpi`?
    /// The same measurement the overlay surfaces make, without a window.
    pub fn plan_fit(
        &self,
        current: &ClockText,
        worst_case: &WorstCase,
        region: PixelSize,
        dpi: u32,
        font_pt: u8,
        style: TextStyle,
    ) -> Result<Fit, RenderError> {
        self.plan_fit_with(
            &self.family_wide,
            current,
            worst_case,
            region,
            dpi,
            font_pt,
            style,
        )
    }

    /// [`Self::plan_fit`] for a family override that is not applied yet
    /// (`None` = system font): Settings measures its draft with this.
    #[allow(clippy::too_many_arguments)]
    pub fn plan_fit_for(
        &self,
        family: Option<&str>,
        current: &ClockText,
        worst_case: &WorstCase,
        region: PixelSize,
        dpi: u32,
        font_pt: u8,
        style: TextStyle,
    ) -> Result<Fit, RenderError> {
        let family = family.map_or_else(system_font_family, str::to_owned);
        self.plan_fit_with(
            &null_terminated(&family),
            current,
            worst_case,
            region,
            dpi,
            font_pt,
            style,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn plan_fit_with(
        &self,
        family_wide: &[u16],
        current: &ClockText,
        worst_case: &WorstCase,
        region: PixelSize,
        dpi: u32,
        font_pt: u8,
        style: TextStyle,
    ) -> Result<Fit, RenderError> {
        let font = self.installed_font(family_wide, style);
        auto_fit(font_pt, |size| {
            let font_px = font_size_px(size, dpi).ok_or(RenderError::InvalidScale)?;
            let format = self.text_format_in(family_wide, font_px, style)?;
            let mut measurer = DirectWriteMeasurer {
                renderer: self,
                format: &format,
                font: font.as_ref(),
            };
            plan_fit(
                &mut measurer,
                current,
                worst_case,
                region,
                padding_px(dpi),
                font_px,
            )
        })
    }

    pub(crate) fn font_generation(&self) -> u64 {
        self.font_generation
    }

    /// An opaque ClearType Direct2D target for `hwnd`, at 96 DPI over physical
    /// pixels. `drawn_by` picks the graphics card or the processor.
    pub(crate) fn create_hwnd_target(
        &self,
        hwnd: HWND,
        size: PixelSize,
        drawn_by: D2D1_RENDER_TARGET_TYPE,
    ) -> Result<ID2D1HwndRenderTarget, RenderError> {
        let properties = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: drawn_by,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                // Opaque: keeps ClearType and guarantees nothing shows through.
                alphaMode: D2D1_ALPHA_MODE_IGNORE,
            },
            // 96 DPI over physical pixels; fonts carry the real scale.
            dpiX: 96.0,
            dpiY: 96.0,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: Default::default(),
        };
        let window = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd,
            pixelSize: D2D_SIZE_U {
                width: size.width as u32,
                height: size.height as u32,
            },
            presentOptions: D2D1_PRESENT_OPTIONS_NONE,
        };
        // SAFETY: both property structs outlive the call.
        let target = unsafe { self.d2d.CreateHwndRenderTarget(&properties, &window) }
            .map_err(native("CreateHwndRenderTarget"))?;
        // SAFETY: freshly created target.
        unsafe { target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE) };
        Ok(target)
    }

    pub(crate) fn text_format(
        &self,
        font_px: f32,
        style: TextStyle,
    ) -> Result<IDWriteTextFormat, RenderError> {
        self.text_format_in(&self.family_wide, font_px, style)
    }

    /// [`Self::text_format`] in another family, the system font when `family`
    /// is not installed. For a calendar theme's font.
    pub(crate) fn text_format_family(
        &self,
        family: &str,
        font_px: f32,
        style: TextStyle,
    ) -> Result<IDWriteTextFormat, RenderError> {
        let family = if font_family_exists(family) {
            family.to_owned()
        } else {
            system_font_family()
        };
        self.text_format_in(&null_terminated(&family), font_px, style)
    }

    /// The font that a format of [`Self::text_format_in`] draws with, `None` if the
    /// family is not installed.
    fn installed_font(&self, family_wide: &[u16], style: TextStyle) -> Option<IDWriteFont> {
        let (weight, slant) = weight_and_slant(style);
        let mut collection: Option<IDWriteFontCollection> = None;
        let mut index = 0;
        let mut exists = windows_core::BOOL(0);
        // SAFETY: valid interfaces and out-parameters; the name is NUL-terminated.
        unsafe {
            let found = self.dwrite.GetSystemFontCollection(&mut collection, false);
            found.ok().ok()?;
            let collection = collection?;
            collection
                .FindFamilyName(family_wide.as_ptr(), &mut index, &mut exists)
                .ok()
                .ok()?;
            if exists.0 == 0 {
                return None;
            }
            let family = collection.GetFontFamily(index).ok()?;
            family
                .GetFirstMatchingFont(weight, DWRITE_FONT_STRETCH_NORMAL, slant)
                .ok()
        }
    }

    fn text_format_in(
        &self,
        family_wide: &[u16],
        font_px: f32,
        style: TextStyle,
    ) -> Result<IDWriteTextFormat, RenderError> {
        let (weight, slant) = weight_and_slant(style);
        // SAFETY: `family_wide` is NUL-terminated and outlives the call.
        let format = unsafe {
            self.dwrite.CreateTextFormat(
                family_wide.as_ptr(),
                None,
                weight,
                slant,
                DWRITE_FONT_STRETCH_NORMAL,
                font_px,
                windows_core::w!("").as_ptr(),
            )
        }
        .map_err(native("CreateTextFormat"))?;
        // SAFETY: valid interface; these only set properties.
        unsafe {
            // Overflow is reported, never hidden by wrapping or trimming.
            format
                .SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)
                .ok()
                .map_err(native("SetWordWrapping"))?;
            format
                .SetTextAlignment(match style.alignment {
                    TextAlignment::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                    TextAlignment::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                    TextAlignment::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
                })
                .ok()
                .map_err(native("SetTextAlignment"))?;
            format
                .SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)
                .ok()
                .map_err(native("SetParagraphAlignment"))?;
        }
        Ok(format)
    }
    /// Cut a line that is too wide with an ellipsis instead of letting it run on.
    pub(crate) fn trim_with_ellipsis(&self, format: &IDWriteTextFormat) -> Result<(), RenderError> {
        let trimming = DWRITE_TRIMMING {
            granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
            ..Default::default()
        };
        // SAFETY: valid factory and format; the format keeps the sign alive.
        unsafe {
            let sign = self
                .dwrite
                .CreateEllipsisTrimmingSign(format)
                .map_err(native("CreateEllipsisTrimmingSign"))?;
            format
                .SetTrimming(&trimming, &sign)
                .ok()
                .map_err(native("SetTrimming"))
        }
    }

    pub(crate) fn text_layout(
        &self,
        format: &IDWriteTextFormat,
        text: &str,
        width: f32,
        height: f32,
    ) -> Result<crate::bindings::IDWriteTextLayout, RenderError> {
        let units = wide(text);
        // SAFETY: valid factory/format; `units` outlives the call.
        unsafe {
            self.dwrite
                .CreateTextLayout(units.as_ptr(), units.len() as u32, format, width, height)
        }
        .map_err(native("CreateTextLayout"))
    }

    pub(crate) fn metrics(
        &self,
        format: &IDWriteTextFormat,
        text: &str,
        width: f32,
        height: f32,
    ) -> Result<(crate::bindings::IDWriteTextLayout, DWRITE_TEXT_METRICS), RenderError> {
        let layout = self.text_layout(format, text, width, height)?;
        let mut metrics = DWRITE_TEXT_METRICS::default();
        // SAFETY: `metrics` is writable.
        unsafe { layout.GetMetrics(&mut metrics) }
            .ok()
            .map_err(native("GetMetrics"))?;
        Ok((layout, metrics))
    }
}

struct DirectWriteMeasurer<'a> {
    renderer: &'a Renderer,
    format: &'a IDWriteTextFormat,
    /// The installed font that `format` names, where known.
    font: Option<&'a IDWriteFont>,
}
impl TextMeasurer for DirectWriteMeasurer<'_> {
    fn measure_line(&mut self, line: &str) -> Result<Extent, RenderError> {
        let (_, metrics) = self
            .renderer
            .metrics(self.format, line, MEASURE_BOX, MEASURE_BOX)?;
        Ok(Extent {
            // Trailing spaces in a user format still occupy room.
            width: metrics.widthIncludingTrailingWhitespace,
            height: metrics.height,
        })
    }
    fn advances(&mut self, text: &str) -> Result<Option<Vec<f32>>, RenderError> {
        // For a character that the font lacks, others beside it can change font too.
        let known = |font: &IDWriteFont, c: char| {
            let mut exists = windows_core::BOOL(0);
            // SAFETY: valid interface and a writable result.
            let asked = unsafe { font.HasCharacter(u32::from(c), &mut exists) };
            asked.is_ok() && exists.0 != 0
        };
        let characters: BTreeSet<char> = text.chars().filter(|c| *c != '\n').collect();
        if !self
            .font
            .is_some_and(|font| characters.iter().all(|c| known(font, *c)))
        {
            return Ok(None);
        }
        let layout = self
            .renderer
            .text_layout(self.format, text, MEASURE_BOX, MEASURE_BOX)?;
        let units = text.encode_utf16().count();
        if units != text.chars().count() {
            return Ok(None);
        }
        // At most one cluster for each UTF-16 unit.
        let mut clusters = vec![DWRITE_CLUSTER_METRICS::default(); units];
        let mut count = 0;
        // SAFETY: a valid layout, a writable buffer of the length given and a count.
        unsafe { layout.GetClusterMetrics(Some(clusters.as_mut_ptr()), units as u32, &mut count) }
            .ok()
            .map_err(native("GetClusterMetrics"))?;
        clusters.truncate(count as usize);
        let mut advances = Vec::with_capacity(units);
        for cluster in clusters {
            advances.push(cluster.width);
            let rest = usize::from(cluster.length).saturating_sub(1);
            advances.extend(std::iter::repeat_n(0.0, rest));
        }
        Ok((advances.len() == units).then_some(advances))
    }
}

pub struct PaintRequest<'a> {
    pub text: &'a ClockText,
    /// Candidates for later dates; see `WorstCase::for_format`.
    pub worst_case: &'a WorstCase,
    pub dpi: u32,
    pub font_pt: u8,
    pub style: TextStyle,
    /// `None` follows the palette's text color.
    pub font_color: Option<FontColor>,
    pub palette: Palette,
    /// The taskbar's own 1px top line, reproduced at the overlay's top edge;
    /// `None` leaves the edge alone.
    pub edge: Option<Rgb>,
    /// `(left, width)` of the area the text is fitted and centred in; `None` is
    /// the whole window. The background always fills the window.
    pub text_area: Option<(i32, i32)>,
    /// Client position, along the taskbar, of a 1px divider marking where the
    /// clock ends and the covered notification area begins; `None` draws none.
    pub divider: Option<i32>,
    /// The taskbar is on the side of the screen: `text_area` is `(top, height)`
    /// and the divider is a horizontal line.
    pub vertical: bool,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PaintOutcome {
    /// Pixels were drawn and presented.
    Painted,
    /// Identical inputs and a live device: nothing to draw.
    Unchanged,
    /// Current or future text does not fit. Nothing was drawn; the caller hides
    /// this overlay so the native clock remains available.
    Overflow(Overflow),
}

#[derive(Clone, Debug, PartialEq)]
struct PaintKey {
    lines: Vec<String>,
    palette: Palette,
    edge: Option<Rgb>,
    divider: Option<i32>,
    vertical: bool,
    text_area: Option<(i32, i32)>,
    font_bits: u32,
    style: TextStyle,
    font_color: Option<FontColor>,
    region: PixelSize,
    font_generation: u64,
    device_generation: u64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
struct VerdictKey {
    font_bits: u32,
    style: TextStyle,
    region: PixelSize,
    padding: i32,
    worst_case: u64,
    font_generation: u64,
}

/// One HWND's drawing state. Dropping it releases the render target and brush
/// (COM `Release`); there are no raw handles to leak.
pub struct ClockSurface {
    hwnd: HWND,
    target: Option<ID2D1HwndRenderTarget>,
    brush: Option<(Rgb, ID2D1SolidColorBrush)>,
    format: Option<(u32, u64, TextStyle, IDWriteTextFormat)>,
    /// Worst-case measurement only changes with font, region or format.
    verdict: Option<(VerdictKey, Fit)>,
    painted: Option<PaintKey>,
    /// What [`Self::fill`] drew, while it is still what the window shows.
    filled: Option<(PixelSize, Palette, Option<Rgb>)>,
    /// Identifies a render-target incarnation so a recreated device always repaints.
    device_generation: u64,
    _ui_thread: PhantomData<*const ()>,
}
impl ClockSurface {
    /// Discard device-dependent resources (also what `D2DERR_RECREATE_TARGET`
    /// does). The next `paint` recreates them and repaints. Also the hook used
    /// by tests to exercise the loss path without a GPU reset.
    pub fn invalidate_device(&mut self) {
        self.brush = None;
        self.target = None;
        self.painted = None;
        self.filled = None;
        self.device_generation += 1;
    }
    /// Force the next `paint` or `fill` to draw even if nothing else changed.
    pub fn mark_dirty(&mut self) {
        self.painted = None;
        self.filled = None;
    }

    /// Fill the window with the overlay background. Used for the opaque cover
    /// over the Windows clock when the visible clock sits on the left.
    pub fn fill(
        &mut self,
        renderer: &Renderer,
        palette: Palette,
        edge: Option<Rgb>,
    ) -> Result<PaintOutcome, RenderError> {
        let region = self.client_size()?;
        if region.width == 0 || region.height == 0 {
            return Ok(PaintOutcome::Overflow(Overflow {
                required: PixelSize {
                    width: 1,
                    height: 1,
                },
                available: region,
            }));
        }
        let filled = Some((region, palette, edge));
        if self.filled == filled && self.target.is_some() {
            return Ok(PaintOutcome::Unchanged);
        }
        let background = color(palette.background);
        // One retry: the first EndDraw may report a lost device.
        for attempt in 0..2 {
            self.ensure_target(renderer, region)?;
            let target = self.target.clone().expect("ensured above");
            let edge_brush = match edge {
                Some(rgb) => {
                    let value = color(rgb);
                    // SAFETY: `value` outlives the call.
                    Some(
                        unsafe { target.CreateSolidColorBrush(&value, None) }
                            .map_err(native("CreateSolidColorBrush"))?,
                    )
                }
                None => None,
            };
            // SAFETY: draw calls are bracketed on the UI thread that owns the target.
            let drawn = unsafe {
                target.BeginDraw();
                target.Clear(Some(&background));
                if let Some(edge_brush) = &edge_brush {
                    let rect = D2D_RECT_F {
                        left: 0.0,
                        top: 0.0,
                        right: region.width as f32,
                        bottom: 1.0,
                    };
                    target.FillRectangle(core::ptr::from_ref(&rect), edge_brush);
                }
                target.EndDraw(None, None)
            };
            match drawn.ok().map_err(native("EndDraw")) {
                Ok(()) => {
                    self.painted = None;
                    self.filled = filled;
                    return Ok(PaintOutcome::Painted);
                }
                Err(RenderError::Native { code, .. })
                    if code == RECREATE_TARGET.0 && attempt == 0 =>
                {
                    self.invalidate_device();
                }
                Err(error) => return Err(error),
            }
        }
        unreachable!("the second attempt always returns")
    }
    fn client_size(&self) -> Result<PixelSize, RenderError> {
        let mut rect = RECT::default();
        // SAFETY: `rect` is writable and the HWND is owned by this UI thread.
        unsafe { GetClientRect(self.hwnd, &mut rect) }
            .ok()
            .map_err(native("GetClientRect"))?;
        Ok(PixelSize {
            width: rect.right.saturating_sub(rect.left).max(0),
            height: rect.bottom.saturating_sub(rect.top).max(0),
        })
    }
    fn ensure_target(
        &mut self,
        renderer: &Renderer,
        size: PixelSize,
    ) -> Result<&ID2D1HwndRenderTarget, RenderError> {
        let pixels = D2D_SIZE_U {
            width: size.width as u32,
            height: size.height as u32,
        };
        if let Some(target) = &self.target {
            // SAFETY: valid target.
            let current = unsafe { target.GetPixelSize() };
            if current.width != pixels.width || current.height != pixels.height {
                // SAFETY: valid target; `pixels` outlives the call.
                if unsafe { target.Resize(&pixels) }.is_err() {
                    self.invalidate_device();
                } else {
                    self.painted = None;
                }
            }
        }
        if self.target.is_none() {
            // The graphics card's driver takes many megabytes in our process, and
            // this window is small and rarely changes.
            let target =
                renderer.create_hwnd_target(self.hwnd, size, D2D1_RENDER_TARGET_TYPE_SOFTWARE)?;
            self.target = Some(target);
            self.brush = None;
            self.painted = None;
        }
        Ok(self.target.as_ref().expect("target created above"))
    }
    fn text_format(
        &mut self,
        renderer: &Renderer,
        font_px: f32,
        style: TextStyle,
    ) -> Result<IDWriteTextFormat, RenderError> {
        let bits = font_px.to_bits();
        if let Some((cached_bits, generation, cached_style, format)) = &self.format
            && *cached_bits == bits
            && *cached_style == style
            && *generation == renderer.font_generation
        {
            return Ok(format.clone());
        }
        let format = renderer.text_format(font_px, style)?;
        self.format = Some((bits, renderer.font_generation, style, format.clone()));
        Ok(format)
    }

    /// Measure, decide fit, then draw. Layout is always measured before pixels are
    /// touched; an overflow leaves the previous frame untouched and unshown.
    pub fn paint(
        &mut self,
        renderer: &Renderer,
        request: &PaintRequest<'_>,
    ) -> Result<PaintOutcome, RenderError> {
        let font_px =
            font_size_px(request.font_pt, request.dpi).ok_or(RenderError::InvalidScale)?;
        let padding = padding_px(request.dpi);
        let region = self.client_size()?;
        if region.width == 0 || region.height == 0 {
            return Ok(PaintOutcome::Overflow(Overflow {
                required: PixelSize {
                    width: padding.saturating_mul(2),
                    height: 1,
                },
                available: region,
            }));
        }
        let slot = request.text_area.map_or(region, |(_, length)| {
            if request.vertical {
                PixelSize {
                    width: region.width,
                    height: length.clamp(1, region.height),
                }
            } else {
                PixelSize {
                    width: length.clamp(1, region.width),
                    height: region.height,
                }
            }
        });
        // Cache the fitted size for future date samples so ordinary ticks do
        // not repeatedly search sizes or change the appearance.
        let key = VerdictKey {
            font_bits: font_px.to_bits(),
            style: request.style,
            region: slot,
            padding,
            worst_case: request.worst_case.fingerprint(),
            font_generation: renderer.font_generation,
        };
        let future = match &self.verdict {
            Some((cached, verdict)) if *cached == key => *verdict,
            _ => {
                let verdict = renderer.plan_fit(
                    &ClockText { lines: Vec::new() },
                    request.worst_case,
                    slot,
                    request.dpi,
                    request.font_pt,
                    request.style,
                )?;
                self.verdict = Some((key, verdict));
                verdict
            }
        };
        let mut layout = match future {
            Fit::Fits(layout) => layout,
            Fit::Overflow(overflow) => {
                self.painted = None;
                return Ok(PaintOutcome::Overflow(overflow));
            }
        };
        let mut format = self.text_format(renderer, layout.font_px, request.style)?;
        let current = WorstCase::from_lines(Vec::<Vec<String>>::new());
        let mut measurer = DirectWriteMeasurer {
            renderer,
            format: &format,
            font: None,
        };
        if matches!(
            plan_fit(
                &mut measurer,
                request.text,
                &current,
                slot,
                padding,
                layout.font_px
            )?,
            Fit::Overflow(_)
        ) {
            // The date samples are finite: also fit any unseen current text.
            match renderer.plan_fit(
                request.text,
                request.worst_case,
                slot,
                request.dpi,
                request.font_pt,
                request.style,
            )? {
                Fit::Fits(fitted) => layout = fitted,
                Fit::Overflow(overflow) => {
                    self.painted = None;
                    return Ok(PaintOutcome::Overflow(overflow));
                }
            }
            format = self.text_format(renderer, layout.font_px, request.style)?;
        }
        let font_px = layout.font_px;

        let paint_key = PaintKey {
            lines: request.text.lines.clone(),
            palette: request.palette,
            edge: request.edge,
            divider: request.divider,
            vertical: request.vertical,
            text_area: request.text_area,
            font_bits: font_px.to_bits(),
            style: request.style,
            font_color: request.font_color,
            region,
            font_generation: renderer.font_generation,
            device_generation: self.device_generation,
        };
        if self.painted.as_ref() == Some(&paint_key) && self.target.is_some() {
            return Ok(PaintOutcome::Unchanged);
        }

        self.filled = None;
        // One retry: the first EndDraw may report a lost device.
        for attempt in 0..2 {
            let device_generation = self.device_generation;
            match self.draw(renderer, &format, request, (region, slot), padding) {
                Ok(Some(overflow)) => {
                    self.painted = None;
                    return Ok(PaintOutcome::Overflow(overflow));
                }
                Ok(None) => {
                    self.painted = Some(PaintKey {
                        device_generation: self.device_generation,
                        ..paint_key
                    });
                    return Ok(PaintOutcome::Painted);
                }
                Err(RenderError::Native { code, .. })
                    if code == RECREATE_TARGET.0 && attempt == 0 =>
                {
                    self.invalidate_device();
                    debug_assert_ne!(device_generation, self.device_generation);
                }
                Err(error) => {
                    self.painted = None;
                    return Err(error);
                }
            }
        }
        unreachable!("the second attempt always returns")
    }

    fn draw(
        &mut self,
        renderer: &Renderer,
        format: &IDWriteTextFormat,
        request: &PaintRequest<'_>,
        (region, slot): (PixelSize, PixelSize),
        padding: i32,
    ) -> Result<Option<Overflow>, RenderError> {
        let box_width = (slot.width - padding * 2).max(1) as f32;
        let box_height = slot.height as f32;
        let text = request.text.lines.join("\n");
        let (layout, metrics) = renderer.metrics(format, &text, box_width, box_height)?;
        // Final guard on the exact layout being drawn: no silent truncation.
        if metrics.widthIncludingTrailingWhitespace > box_width + 0.5
            || metrics.height > box_height + 0.5
        {
            return Ok(Some(Overflow {
                required: PixelSize {
                    width: (metrics.widthIncludingTrailingWhitespace.ceil() as i32)
                        .saturating_add(padding * 2),
                    height: metrics.height.ceil() as i32,
                },
                available: slot,
            }));
        }
        self.ensure_target(renderer, region)?;
        let palette = request.palette;
        let target = self.target.clone().expect("ensured above");
        // High contrast always wins: the system palette decides text color there.
        let text_color = match request.font_color {
            Some(FontColor { r, g, b })
                if palette.kind != crate::theme::PaletteKind::HighContrast =>
            {
                Rgb::new(r, g, b)
            }
            _ => palette.foreground,
        };
        let brush = match &self.brush {
            Some((cached, brush)) if *cached == text_color => brush.clone(),
            _ => {
                let value = color(text_color);
                // SAFETY: `value` outlives the call.
                let brush = unsafe { target.CreateSolidColorBrush(&value, None) }
                    .map_err(native("CreateSolidColorBrush"))?;
                self.brush = Some((text_color, brush.clone()));
                brush
            }
        };
        let background = color(palette.background);
        let solid = |rgb: Rgb| {
            let value = color(rgb);
            // SAFETY: `value` outlives the call.
            unsafe { target.CreateSolidColorBrush(&value, None) }
                .map_err(native("CreateSolidColorBrush"))
        };
        // The taskbar's own 1px line, so the overlay joins it instead of cutting it.
        let edge_brush = request.edge.map(solid).transpose()?;
        // Where the clock ends and the covered notification area begins: a subtle
        // step off the background, lighter on dark layouts and darker on light
        // ones, so it reads as a seam and not a border.
        let divider = match request.divider {
            Some(at) => Some((at, solid(subtle_divider(palette.background))?)),
            None => None,
        };
        let text_start = request.text_area.map_or(0, |(start, _)| start);
        let (text_left, text_top) = if request.vertical {
            (0, text_start)
        } else {
            (text_start, 0)
        };
        // SAFETY: draw calls are bracketed on the UI thread that owns the target.
        unsafe {
            target.BeginDraw();
            target.Clear(Some(&background));
            if let Some(edge_brush) = &edge_brush {
                let rect = D2D_RECT_F {
                    left: 0.0,
                    top: 0.0,
                    right: region.width as f32,
                    bottom: 1.0,
                };
                target.FillRectangle(core::ptr::from_ref(&rect), edge_brush);
            }
            if let Some((divider, divider_brush)) = &divider {
                let (at, next) = (*divider as f32, (*divider + 1) as f32);
                let rect = if request.vertical {
                    D2D_RECT_F {
                        left: 0.0,
                        top: at,
                        right: region.width as f32,
                        bottom: next,
                    }
                } else {
                    D2D_RECT_F {
                        left: at,
                        top: 0.0,
                        right: next,
                        bottom: region.height as f32,
                    }
                };
                target.FillRectangle(core::ptr::from_ref(&rect), divider_brush);
            }
            target.DrawTextLayout(
                Vector2 {
                    x: (text_left + padding) as f32,
                    y: text_top as f32,
                },
                &layout,
                &brush,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
            );
            target.EndDraw(None, None)
        }
        .ok()
        .map_err(native("EndDraw"))?;
        Ok(None)
    }
}
