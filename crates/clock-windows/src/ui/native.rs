//! Direct2D pieces and message helpers of the app's drawn windows (UI thread only).
use super::ClientRect;
use crate::{
    bindings::*,
    render::{
        PixelSize, RenderError, Renderer,
        native::{color, native},
    },
    theme::Rgb,
};
use std::time::Duration;

/// A frame waits for input that is already queued, but while more keeps coming no
/// longer than this.
pub(crate) const LONGEST_WAIT: Duration = Duration::from_millis(33);

pub(crate) fn to_d2d_rect(r: ClientRect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.left as f32,
        top: r.top as f32,
        right: r.right as f32,
        bottom: r.bottom as f32,
    }
}

pub(crate) fn to_rounded_rect(r: ClientRect, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect: to_d2d_rect(r),
        radiusX: radius,
        radiusY: radius,
    }
}

pub(crate) fn to_d2d_stroke_rect(r: ClientRect, stroke_px: f32) -> D2D_RECT_F {
    let half = stroke_px * 0.5;
    D2D_RECT_F {
        left: r.left as f32 + half,
        top: r.top as f32 + half,
        right: r.right as f32 - half,
        bottom: r.bottom as f32 - half,
    }
}

/// The client coordinates packed into a mouse message.
pub(crate) fn unpack_client_point(lp: LPARAM) -> (i32, i32) {
    (
        i32::from(lp as u16 as i16),
        i32::from((lp >> 16) as u16 as i16),
    )
}

/// A window's render target and its one solid brush. A lost device drops both;
/// `device_generation` tells a cached frame that it is gone.
#[derive(Default)]
pub(crate) struct Target {
    target: Option<ID2D1HwndRenderTarget>,
    brush: Option<ID2D1SolidColorBrush>,
    device_generation: u64,
}
impl Target {
    pub(crate) fn device_generation(&self) -> u64 {
        self.device_generation
    }
    pub(crate) fn exists(&self) -> bool {
        self.target.is_some()
    }
    pub(crate) fn invalidate(&mut self) {
        self.brush = None;
        self.target = None;
        self.device_generation += 1;
    }
    /// The target and brush at `size`, and whether what they showed is gone.
    pub(crate) fn ensure(
        &mut self,
        renderer: &Renderer,
        hwnd: HWND,
        size: PixelSize,
    ) -> Result<(ID2D1HwndRenderTarget, ID2D1SolidColorBrush, bool), RenderError> {
        let pixels = D2D_SIZE_U {
            width: size.width as u32,
            height: size.height as u32,
        };
        let mut fresh = false;
        if let Some(target) = &self.target {
            // SAFETY: valid render target owned by this UI thread.
            let current = unsafe { target.GetPixelSize() };
            if current.width != pixels.width || current.height != pixels.height {
                // SAFETY: valid target; `pixels` outlives the call.
                if unsafe { target.Resize(&pixels) }.is_err() {
                    self.invalidate();
                } else {
                    fresh = true;
                }
            }
        }
        if self.target.is_none() {
            let target =
                renderer.create_hwnd_target(hwnd, size, D2D1_RENDER_TARGET_TYPE_DEFAULT)?;
            let initial = color(Rgb::new(0, 0, 0));
            // SAFETY: `initial` outlives the call.
            let brush = unsafe { target.CreateSolidColorBrush(&initial, None) }
                .map_err(native("CreateSolidColorBrush"))?;
            self.target = Some(target);
            self.brush = Some(brush);
            fresh = true;
        }
        Ok((
            self.target.clone().expect("target created above"),
            self.brush.clone().expect("brush created above"),
            fresh,
        ))
    }
}
