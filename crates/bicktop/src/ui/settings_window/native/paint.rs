use super::*;

pub(super) fn paint_settings(hwnd: HWND) {
    let Some(raw) = SettingsWindowState::pointer(hwnd) else {
        return;
    };
    // SAFETY: raw is valid for the duration of WM_PAINT on this UI thread.
    let state = unsafe { &mut *raw };
    let Some((width, height, scale)) = state.metrics() else {
        return;
    };
    let mut paint = PAINTSTRUCT::default();
    // SAFETY: paint is a valid out structure and hwnd is live.
    let hdc = unsafe { BeginPaint(hwnd, &mut paint) };
    if hdc.0.is_null() {
        return;
    }
    let rendered = render_settings_frame(
        &state.settings,
        state.page,
        (width, height),
        scale,
        SettingsRenderState {
            scroll_dip: state.scroll_dip,
            hovered: state.hovered,
            pressed: state.pressed,
            search_query: &state.search_query,
            search_focused: state.search_focused,
            editing_slider: state
                .editing_slider
                .as_ref()
                .map(|(id, buf)| (*id, buf.as_str())),
            expanded_sections: state.expanded_sections,
            recording_hotkey: state.recording_hotkey,
            presets: &state.presets,
            preset_name_draft: &state.preset_name_draft,
            preset_name_focused: state.preset_name_focused,
            filter_axis: Some(&state.filter_axis),
        },
    );
    if let Ok(mut frame) = rendered {
        if let Some((previous_visual, fraction)) = state.visual_transition_state() {
            if fraction < 1.0
                && let Ok(previous) = render_settings_frame(
                    &state.settings,
                    state.page,
                    (width, height),
                    scale,
                    SettingsRenderState {
                        scroll_dip: state.scroll_dip,
                        hovered: previous_visual.hovered,
                        pressed: previous_visual.pressed,
                        search_query: &state.search_query,
                        search_focused: state.search_focused,
                        editing_slider: state
                            .editing_slider
                            .as_ref()
                            .map(|(id, buf)| (*id, buf.as_str())),
                        expanded_sections: state.expanded_sections,
                        recording_hotkey: state.recording_hotkey,
                        presets: &state.presets,
                        preset_name_draft: &state.preset_name_draft,
                        preset_name_focused: state.preset_name_focused,
                        filter_axis: Some(&state.filter_axis),
                    },
                )
                && let Ok(blended) =
                    compose_transition(&previous, &frame, fraction, scale, 0.0, 0.0, false)
            {
                frame = blended;
            } else if fraction >= 1.0 {
                state.finish_visual_transition();
            }
        }
        if let (Some(previous_page), Some(started)) =
            (state.previous_page, state.page_transition_started)
        {
            let time_scale = state
                .settings
                .ui_motion_time_scale(crate::app::system_animations_enabled());
            let duration = (0.220 / time_scale.max(0.001)).max(0.001);
            let fraction = (started.elapsed().as_secs_f32() / duration).clamp(0.0, 1.0);
            if fraction < 1.0
                && let Ok(previous) = render_settings_frame(
                    &state.settings,
                    previous_page,
                    (width, height),
                    scale,
                    SettingsRenderState {
                        scroll_dip: state.previous_scroll_dip,
                        hovered: None,
                        pressed: None,
                        search_query: "",
                        search_focused: false,
                        editing_slider: None,
                        expanded_sections: state.expanded_sections,
                        recording_hotkey: state.recording_hotkey,
                        presets: &state.presets,
                        preset_name_draft: &state.preset_name_draft,
                        preset_name_focused: state.preset_name_focused,
                        filter_axis: Some(&state.filter_axis),
                    },
                )
                && let Ok(blended) =
                    compose_transition(&previous, &frame, fraction, scale, 8.0, 3.0, true)
            {
                frame = blended;
            } else if fraction >= 1.0 {
                state.previous_page = None;
                state.previous_scroll_dip = 0.0;
                state.page_transition_started = None;
            }
        }
        if !state.motion_transition_active() {
            // SAFETY: The transition timer belongs to this live window.
            let _ = unsafe { KillTimer(Some(hwnd), SETTINGS_MOTION_TIMER) };
        }
        blit_frame(hdc, &frame);
    } else {
        // SAFETY: A solid fill is a safe fallback if Direct2D temporarily fails.
        unsafe {
            let brush = windows::Win32::Graphics::Gdi::CreateSolidBrush(COLORREF(0x0020_2020));
            if !brush.0.is_null() {
                let client = RECT {
                    left: 0,
                    top: 0,
                    right: width as i32,
                    bottom: height as i32,
                };
                FillRect(hdc, &client, brush);
                let _ = windows::Win32::Graphics::Gdi::DeleteObject(brush.into());
            }
        }
    }
    // SAFETY: hdc came from BeginPaint for hwnd and must be paired with EndPaint.
    unsafe {
        let _ = EndPaint(hwnd, &paint);
    }
}

fn compose_transition(
    previous: &Frame,
    current: &Frame,
    fraction: f32,
    scale: f32,
    new_travel_dip: f32,
    old_travel_dip: f32,
    content_only: bool,
) -> Result<Frame, String> {
    let width = current.width();
    let height = current.height();
    if previous.width() != width || previous.height() != height {
        return Err("设置页面动画尺寸不一致".to_owned());
    }
    let mut pixels = current.pixels().to_vec();
    let content_left = if content_only {
        (bicktop_core::SETTINGS_NAV_WIDTH_DIP * scale).round() as usize
    } else {
        0
    };
    let content_top = if content_only {
        (96.0 * scale).round() as usize
    } else {
        0
    };
    let new_offset = ((1.0 - bicktop_core::Easing::EaseOutCubic.apply_clamped(fraction))
        * new_travel_dip
        * scale)
        .round() as isize;
    let old_offset = (-bicktop_core::Easing::EaseInQuad.apply_clamped(fraction)
        * old_travel_dip
        * scale)
        .round() as isize;
    let new_alpha = bicktop_core::Easing::EaseOutCubic.apply_clamped(fraction);
    let stride = width as usize * 4;
    for y in content_top..height as usize {
        let new_source_y = y as isize - new_offset;
        let old_source_y = y as isize + old_offset;
        for x in content_left..width as usize {
            if new_source_y < content_top as isize || new_source_y >= height as isize {
                continue;
            }
            if old_source_y < content_top as isize || old_source_y >= height as isize {
                let source = &current.pixels()[new_source_y as usize * stride + x * 4..][..4];
                pixels[y * stride + x * 4..][..4].copy_from_slice(source);
                continue;
            }
            let old = &previous.pixels()[old_source_y as usize * stride + x * 4..][..4];
            let new = &current.pixels()[new_source_y as usize * stride + x * 4..][..4];
            for channel in 0..4 {
                let value =
                    old[channel] as f32 * (1.0 - new_alpha) + new[channel] as f32 * new_alpha;
                pixels[y * stride + x * 4 + channel] = value.round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    Frame::from_bgra(width, height, pixels)
}

fn blit_frame(hdc: windows::Win32::Graphics::Gdi::HDC, frame: &Frame) {
    let width = frame.width() as i32;
    let height = frame.height() as i32;
    if width <= 0 || height <= 0 {
        return;
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        },
        bmiColors: [RGBQUAD::default()],
    };
    // SAFETY: frame pixels remain alive for the call and describe a top-down 32-bit DIB.
    let _ = unsafe {
        StretchDIBits(
            hdc,
            0,
            0,
            width,
            height,
            0,
            0,
            width,
            height,
            Some(frame.pixels().as_ptr().cast()),
            &info,
            DIB_RGB_COLORS,
            SRCCOPY,
        )
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid_frame(width: u32, height: u32, value: u8) -> Frame {
        Frame::from_bgra(
            width,
            height,
            [value, value, value, 255].repeat((width * height) as usize),
        )
        .expect("solid frame")
    }

    #[test]
    fn transition_blend_and_content_region_are_exact_at_endpoints() {
        let previous = solid_frame(256, 120, 20);
        let current = solid_frame(256, 120, 180);
        let start =
            compose_transition(&previous, &current, 0.0, 1.0, 0.0, 0.0, false).expect("start");
        assert_eq!(start.pixels()[0], 20);
        let end = compose_transition(&previous, &current, 1.0, 1.0, 0.0, 0.0, false).expect("end");
        assert_eq!(end.pixels()[0], 180);

        let page_start =
            compose_transition(&previous, &current, 0.0, 1.0, 8.0, 3.0, true).expect("page start");
        assert_eq!(page_start.pixels()[0], 180, "navigation rail stays current");
        let content = (110 * 256 + 240) * 4;
        assert_eq!(page_start.pixels()[content], 20);
    }
}
