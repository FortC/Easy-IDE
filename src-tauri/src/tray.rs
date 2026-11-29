//! 系统托盘：图标 + 右键菜单（显示主窗口 / 新建独立窗口 / 退出），双击左键唤起主窗口。
//! 多实例策略：仅首个持有命名互斥锁的主实例创建系统托盘；后续独立分身窗口不创建重复托盘，
//! 点击关闭按钮直接干净退出该独立进程（自动清理该窗口的终端与子进程），互不干扰。

use std::sync::atomic::{AtomicBool, Ordering};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

/// 托盘是否创建成功。关闭按钮的行为依赖它：托盘不可用或当前为独立分身窗口时走正常关闭退出。
static TRAY_READY: AtomicBool = AtomicBool::new(false);

/// 关闭窗口是否应隐藏到托盘（仅持有系统托盘的主实例返回 true，独立分身窗口返回 false）
pub fn minimize_to_tray_enabled() -> bool {
    TRAY_READY.load(Ordering::SeqCst)
}

/// 尝试以 OS 命名互斥量认领唯一托盘所有权：
/// - 首个启动的 EasyIDE 实例成功认领并保留句柄直至进程结束（崩溃也由内核自动释放）
/// - 后续并行打开的分身实例立即关闭句柄并返回 false，不创建重复托盘图标
#[cfg(target_os = "windows")]
fn claim_primary_tray_lock() -> bool {
    use std::ffi::c_void;
    use std::sync::atomic::AtomicIsize;

    const ERROR_ALREADY_EXISTS: u32 = 183;
    static PRIMARY_MUTEX_HANDLE: AtomicIsize = AtomicIsize::new(0);

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateMutexW(
            lp_mutex_attributes: *const c_void,
            b_initial_owner: i32,
            lp_name: *const u16,
        ) -> isize;
        fn GetLastError() -> u32;
        fn CloseHandle(h: isize) -> i32;
    }

    if PRIMARY_MUTEX_HANDLE.load(Ordering::SeqCst) != 0 {
        return true;
    }
    let name: Vec<u16> = "Local\\EasyIDE_PrimaryTrayMutex\0".encode_utf16().collect();
    unsafe {
        let handle = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        if handle == 0 {
            return false;
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(handle);
            return false;
        }
        PRIMARY_MUTEX_HANDLE.store(handle, Ordering::SeqCst);
        true
    }
}

#[cfg(not(target_os = "windows"))]
fn claim_primary_tray_lock() -> bool {
    true
}

/// 创建托盘图标与右键菜单。非主实例直接跳过；主实例创建失败返回 Err 由调用方降级。
pub fn init(app: &AppHandle) -> tauri::Result<()> {
    if !claim_primary_tray_lock() {
        return Ok(());
    }

    let show = MenuItem::with_id(app, "show-window", "显示主窗口", true, None::<&str>)?;
    let new_win = MenuItem::with_id(app, "new-window", "新建独立窗口", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit-app", "退出", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&show, &new_win, &sep, &quit])?;

    let mut builder = TrayIconBuilder::with_id("easyide-tray")
        .tooltip("EasyIDE")
        .menu(&menu)
        // 菜单只在右键弹出；左键双击留给"显示主窗口"
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show-window" => show_main_window(app),
            "new-window" => {
                if let Err(e) = crate::commands::vault::spawn_new_instance(None) {
                    eprintln!("[托盘] 启动新窗口失败：{}", e);
                }
            }
            // 真正退出：触发 RunEvent::ExitRequested/Exit，退出清理钩子随之执行
            "quit-app" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            // 双击托盘图标 = 显示主窗口
            if let TrayIconEvent::DoubleClick { button: MouseButton::Left, .. } = event {
                show_main_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    } else {
        eprintln!("[托盘] 未找到应用图标，托盘图标可能显示异常");
    }
    // 托盘由 App 资源表持引用，此处返回值可直接丢弃
    builder.build(app)?;
    TRAY_READY.store(true, Ordering::SeqCst);
    Ok(())
}

/// 显示并聚焦主窗口（托盘菜单与双击图标共用）
fn show_main_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}
