use std::mem::size_of;

use tauri::{
    menu::ContextMenu,
    tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconEvent},
    Manager,
};
use windows_sys::Win32::{
    Foundation::{POINT, RECT},
    Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST},
    UI::WindowsAndMessaging::{
        GetAncestor, GetClassNameW, GetWindowRect, PostMessageW, SetForegroundWindow,
        TrackPopupMenuEx, WindowFromPoint, GA_ROOT, TPMPARAMS, TPM_BOTTOMALIGN, TPM_HORIZONTAL,
        TPM_LEFTALIGN, TPM_RIGHTALIGN, TPM_RIGHTBUTTON, TPM_TOPALIGN, TPM_VERTICAL, TPM_WORKAREA,
        WM_NULL,
    },
};

use crate::State;

enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

fn taskbar_bounds(point: POINT) -> Option<RECT> {
    unsafe {
        let window = WindowFromPoint(point);
        if window.is_null() {
            return None;
        }
        let root = GetAncestor(window, GA_ROOT);
        if root.is_null() {
            return None;
        }
        let mut class_name = [0u16; 64];
        let length = GetClassNameW(root, class_name.as_mut_ptr(), class_name.len() as i32);
        if length <= 0 {
            return None;
        }
        let class_name = &class_name[..length as usize];
        if !["Shell_TrayWnd", "Shell_SecondaryTrayWnd"]
            .iter()
            .any(|name| class_name.iter().copied().eq(name.encode_utf16()))
        {
            return None;
        }
        let mut bounds = RECT::default();
        (GetWindowRect(root, &mut bounds) != 0).then_some(bounds)
    }
}

fn docked_edge(bar: RECT, monitor: RECT) -> Edge {
    if bar.right - bar.left < bar.bottom - bar.top {
        if (bar.left - monitor.left).abs() < (monitor.right - bar.right).abs() {
            Edge::Left
        } else {
            Edge::Right
        }
    } else if (bar.top - monitor.top).abs() < (monitor.bottom - bar.bottom).abs() {
        Edge::Top
    } else {
        Edge::Bottom
    }
}

fn menu_placement(point: POINT, icon: RECT) -> (i32, i32, u32, RECT) {
    let mut monitor = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let has_monitor = unsafe {
        let handle = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
        !handle.is_null() && GetMonitorInfoW(handle, &mut monitor) != 0
    };
    let work = monitor.rcWork;
    let screen = monitor.rcMonitor;
    let taskbar = if has_monitor { taskbar_bounds(point) } else { None };
    let edge = if let Some(bar) = taskbar {
        Some(docked_edge(bar, screen))
    } else if !has_monitor {
        None
    } else if point.x < work.left {
        Some(Edge::Left)
    } else if point.x >= work.right {
        Some(Edge::Right)
    } else if point.y < work.top {
        Some(Edge::Top)
    } else if point.y >= work.bottom {
        Some(Edge::Bottom)
    } else {
        None
    };
    let exclusion = taskbar.unwrap_or(icon);
    let (anchor_x, anchor_y, flags) = match edge {
        Some(Edge::Left) => (
            work.left.max(exclusion.right),
            point.y,
            TPM_LEFTALIGN | TPM_TOPALIGN | TPM_HORIZONTAL,
        ),
        Some(Edge::Right) => (
            work.right.min(exclusion.left),
            point.y,
            TPM_RIGHTALIGN | TPM_TOPALIGN | TPM_HORIZONTAL,
        ),
        Some(Edge::Top) => (
            point.x,
            work.top.max(exclusion.bottom),
            TPM_LEFTALIGN | TPM_TOPALIGN | TPM_VERTICAL,
        ),
        Some(Edge::Bottom) => (
            point.x,
            work.bottom.min(exclusion.top),
            TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_VERTICAL,
        ),
        None => (
            point.x,
            icon.top,
            TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_VERTICAL,
        ),
    };
    (anchor_x, anchor_y, flags, exclusion)
}

pub(crate) fn show_on_click(tray: &TrayIcon, event: TrayIconEvent) -> tauri::Result<()> {
    let TrayIconEvent::Click {
        button: MouseButton::Left | MouseButton::Right,
        button_state: MouseButtonState::Up,
        position,
        rect,
        ..
    } = event
    else {
        return Ok(());
    };
    let menu = tray
        .app_handle()
        .state::<State>()
        .tray_menu
        .lock()
        .unwrap()
        .clone();
    let Some(menu) = menu else {
        return Ok(());
    };
    let native_menu = menu.hpopupmenu()?;
    let point = POINT {
        x: position.x as i32,
        y: position.y as i32,
    };
    let origin = rect.position.to_physical::<i32>(1.0);
    let size = rect.size.to_physical::<i32>(1.0);
    let icon = RECT {
        left: origin.x,
        top: origin.y,
        right: origin.x + size.width,
        bottom: origin.y + size.height,
    };
    tray.with_inner_tray_icon(move |inner| {
        let (anchor_x, anchor_y, flags, exclusion) = menu_placement(point, icon);
        let params = TPMPARAMS {
            cbSize: size_of::<TPMPARAMS>() as u32,
            rcExclude: exclusion,
        };
        let window = inner.window_handle();
        unsafe {
            SetForegroundWindow(window);
            TrackPopupMenuEx(
                native_menu as _,
                flags | TPM_WORKAREA | TPM_RIGHTBUTTON,
                anchor_x,
                anchor_y,
                window,
                &params,
            );
            PostMessageW(window, WM_NULL, 0, 0);
        }
    })?;
    Ok(())
}
