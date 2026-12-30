//! 应用根组件：顶部导航 + 工作台 / 设置页切换，负责线程消息汇合、Toast 与系统托盘。

use std::sync::Arc;

use cpui::{App, AppControl, Bitmap, ToastPosition, Ui, Waker, Window};
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::ui::{self, Settings, Workbench, is_audio_path};

#[derive(PartialEq, Clone, Copy)]
enum Page {
    Workbench,
    Settings,
}

pub struct HearInk {
    page: Page,
    wb: Workbench,
    st: Settings,
    toast: Option<(String, bool)>,
    initial: Option<std::path::PathBuf>,

    /// 窗口图标位图：标题栏左侧的软件图标 + 托盘图标共用。
    icon: Option<Bitmap>,
    tray: Option<TrayIcon>,
    tray_failed: bool,
    hide_pending: bool,
}

impl HearInk {
    pub fn new(initial: Option<std::path::PathBuf>) -> Self {
        let cfg = ui::load_config();
        let icon = Bitmap::from_png(include_bytes!("../assets/icon.png")).ok();
        Self {
            page: Page::Workbench,
            wb: Workbench::new(),
            st: Settings::new(cfg),
            toast: None,
            initial,
            icon,
            tray: None,
            tray_failed: false,
            hide_pending: false,
        }
    }

    /// 创建系统托盘图标与右键菜单（显示主窗口 / 退出）。
    fn init_tray(&mut self, waker: Waker) -> bool {
        let Some(bitmap) = &self.icon else {
            return false;
        };
        let (w, h) = bitmap.size();
        let Ok(icon) = Icon::from_rgba(bitmap.rgba().to_vec(), w, h) else {
            return false;
        };

        let menu = Menu::new();
        let show = MenuItem::with_id("show", "显示主窗口", true, None);
        let quit = MenuItem::with_id("quit", "退出", true, None);
        let _ = menu.append(&show);
        let _ = menu.append(&quit);

        let wake = waker.clone();
        TrayIconEvent::set_event_handler(Some(move |_e: TrayIconEvent| wake.wake()));
        let wake = waker.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |_e: MenuEvent| wake.wake())));

        match TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("HearInk")
            .with_icon(icon)
            .with_menu_on_left_click(false)
            .build()
        {
            Ok(tray) => {
                self.tray = Some(tray);
                true
            }
            Err(_) => false,
        }
    }
}

impl App for HearInk {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let waker = ui.waker();
        ui.set_toast_position(ToastPosition::TopRight);

        self.wb.poll();
        self.st.poll();
        if let Some(n) = self.st.notice.take() {
            self.toast = Some(n);
        }
        if let Some(n) = self.wb.notice.take() {
            self.toast = Some(n);
        }

        if let Some(path) = self.initial.take() {
            self.wb.load_file(path, waker.clone());
        }

        // 拖入音频文件
        let dropped: Vec<std::path::PathBuf> = ui.dropped_files().to_vec();
        if !dropped.is_empty() {
            match dropped.into_iter().find(|p| is_audio_path(p)) {
                Some(path) => {
                    self.page = Page::Workbench;
                    self.wb.load_file(path, waker.clone());
                }
                None => {
                    self.toast = Some(("拖入的文件不是支持的音频格式".to_string(), true));
                }
            }
        }

        let tabs = [(Page::Workbench, "工作台"), (Page::Settings, "设置")];
        let icon = self.icon.clone();

        ui.column().w_fill().h_fill().p(16).gap(12).children(|ui| {
            ui.row().w_fill().gap(12).children(|ui| {
                if let Some(bitmap) = &icon {
                    ui.image(bitmap).size(28, 28);
                }
                ui.heading("HearInk");
                ui.tabs(&mut self.page, &tabs);
            });

            match self.page {
                Page::Workbench => {
                    if let Some(file) = self.wb.view(ui, &self.st.model_dir, self.st.threads) {
                        self.page = Page::Settings;
                        self.st.start_download(&file, waker.clone());
                    }
                }
                Page::Settings => {
                    self.st.view(ui, &waker);
                }
            }
        });

        if let Some((msg, danger)) = self.toast.take() {
            if danger {
                ui.toast(msg).danger();
            } else {
                ui.toast(msg).success();
            }
        }
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        if self.tray.is_none() && !self.tray_failed {
            self.tray_failed = !self.init_tray(app.waker());
        }

        // 左键单击 / 双击托盘图标：显示并聚焦主窗口
        while let Ok(ev) = TrayIconEvent::receiver().try_recv() {
            let show = matches!(
                ev,
                TrayIconEvent::Click {
                    button: tray_icon::MouseButton::Left,
                    button_state: tray_icon::MouseButtonState::Up,
                    ..
                } | TrayIconEvent::DoubleClick { .. }
            );
            if show {
                app.show_window(Window::MAIN);
                app.focus_window(Window::MAIN);
            }
        }

        // 托盘右键菜单
        while let Ok(ev) = MenuEvent::receiver().try_recv() {
            match ev.id().0.as_str() {
                "show" => {
                    app.show_window(Window::MAIN);
                    app.focus_window(Window::MAIN);
                }
                "quit" => {
                    self.tray = None;
                    app.quit();
                    return;
                }
                _ => {}
            }
        }

        if self.hide_pending {
            self.hide_pending = false;
            app.hide_window(Window::MAIN);
        }

        // 没开启托盘驻留且窗口已关闭：退出
        if app.windows().is_empty() {
            self.tray = None;
            app.quit();
        }
    }

    fn close_requested(&mut self, _window: Window) -> bool {
        if self.st.minimize_to_tray && self.tray.is_some() {
            // 拒绝关闭，下一帧 update 里隐藏到托盘
            self.hide_pending = true;
            false
        } else {
            true
        }
    }
}
