//! 应用根组件：顶部导航 + 工作台 / 设置页切换，负责线程消息汇合、Toast 与系统托盘。

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use std::sync::mpsc::{Receiver, channel};

use cpui::{App, AppControl, Appearance, Bitmap, IconName, ToastPosition, Ui, Waker, Window};
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::ui::i18n::{self, tr};
use crate::ui::{self, Settings, Stats, Workbench, about, is_audio_path};

#[derive(PartialEq, Clone, Copy)]
enum Page {
    Workbench,
    Settings,
    Stats,
    About,
}

/// 托盘事件：由托盘回调线程转发，在 `update` 中处理。
enum TrayEv {
    Show,
    Settings,
    Quit,
}

pub struct HearInk {
    page: Page,
    wb: Workbench,
    st: Settings,
    stats: Stats,
    toast: Option<(String, bool)>,
    initial: Option<std::path::PathBuf>,

    /// 窗口图标位图：标题栏左侧的软件图标 + 托盘图标共用。
    icon: Option<Bitmap>,
    tray: Option<TrayIcon>,
    tray_failed: bool,
    tray_rx: Option<Receiver<TrayEv>>,
    hide_pending: bool,
    /// 主题："light" / "dark"；None 跟随系统。
    theme: Option<String>,
    theme_applied: bool,
    /// 左侧栏是否折叠。
    sidebar_collapsed: bool,
    /// 单实例：收到第二次启动的通知后置位，在 `update` 里显示并聚焦主窗口。
    show_flag: Arc<AtomicBool>,
    /// 单实例监听线程是否已启动。
    listener_started: bool,
}

impl HearInk {
    pub fn new(initial: Option<std::path::PathBuf>) -> Self {
        let cfg = ui::load_config();
        i18n::set_en(cfg.language.as_deref() == Some("en"));
        let icon = Bitmap::from_png(include_bytes!("../assets/icon.png")).ok();
        let theme = cfg.theme.clone();
        let sidebar_collapsed = cfg.sidebar_collapsed.unwrap_or(false);
        Self {
            page: Page::Workbench,
            wb: Workbench::new(),
            st: Settings::new(cfg),
            stats: Stats::load(),
            toast: None,
            initial,
            icon,
            tray: None,
            tray_failed: false,
            tray_rx: None,
            hide_pending: false,
            theme,
            theme_applied: false,
            sidebar_collapsed,
            show_flag: Arc::new(AtomicBool::new(false)),
            listener_started: false,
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
        let show = MenuItem::with_id("show", tr("显示页面"), true, None);
        let settings = MenuItem::with_id("settings", tr("设置"), true, None);
        let quit = MenuItem::with_id("quit", tr("退出"), true, None);
        let _ = menu.append(&show);
        let _ = menu.append(&settings);
        let _ = menu.append(&quit);

        // tray-icon 设置了 handler 后就不再往 receiver 通道发事件，所以自己建一条通道转发。
        let (tx, rx) = channel::<TrayEv>();
        let wake = waker.clone();
        let tray_tx = tx.clone();
        TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
            let click = matches!(
                e,
                TrayIconEvent::Click {
                    button: tray_icon::MouseButton::Left,
                    button_state: tray_icon::MouseButtonState::Up,
                    ..
                } | TrayIconEvent::DoubleClick { .. }
            );
            if click && tray_tx.send(TrayEv::Show).is_ok() {
                wake.wake();
            }
        }));
        let wake = waker.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
            let ev = match e.id().0.as_str() {
                "show" => TrayEv::Show,
                "settings" => TrayEv::Settings,
                "quit" => TrayEv::Quit,
                _ => return,
            };
            if tx.send(ev).is_ok() {
                wake.wake();
            }
        })));

        match TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("HearInk")
            .with_icon(icon)
            .with_menu_on_left_click(false)
            .build()
        {
            Ok(tray) => {
                self.tray = Some(tray);
                self.tray_rx = Some(rx);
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
        if !self.theme_applied {
            self.theme_applied = true;
            match self.theme.as_deref() {
                Some("dark") => ui.set_appearance(Appearance::Dark),
                Some("light") => ui.set_appearance(Appearance::Light),
                _ => {}
            }
        }

        if self.hide_pending {
            self.hide_pending = false;
            ui.hide_window();
        }

        self.wb.poll();
        if let Some(info) = self.wb.done.take() {
            self.stats.record(&info);
        }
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
                    self.toast = Some((tr("拖入的文件不是支持的音频 / 视频格式"), true));
                }
            }
        }

        let icon = self.icon.clone();
        let mut toggle_theme = false;
        let mut toggle_lang = false;
        let dark_now = ui.theme().is_dark();
        let collapsed = self.sidebar_collapsed;

        ui.row().w_fill().h_fill().children(|ui| {
            // —— 左侧栏 ——
            let side_w = if collapsed { 52.0 } else { 168.0 };
            ui.column()
                .w(side_w)
                .h_fill()
                .p(8)
                .gap(4)
                .children(|ui| {
                    ui.row().gap(8).items_center().px(6).py(8).children(|ui| {
                        if let Some(bitmap) = &icon {
                            ui.image(bitmap).size(24, 24);
                        }
                        if !collapsed {
                            ui.text("HearInk").font_weight(cpui::FontWeight(700)).text_size(17);
                        }
                    });
                    let items: [(Page, String, IconName); 4] = [
                        (Page::Workbench, tr("工作台"), IconName::Mic),
                        (Page::Stats, tr("统计"), IconName::Diagram),
                        (Page::Settings, tr("设置"), IconName::Settings),
                        (Page::About, tr("关于"), IconName::Info),
                    ];
                    for (page, label, icon_name) in items {
                        let text = if collapsed { "" } else { label.as_str() };
                        ui.sidebar_item(&mut self.page, page, text).icon(icon_name);
                    }
                    ui.spacer();
                    let footer = if collapsed {
                        ui.column().w_fill().gap(2).items_center()
                    } else {
                        ui.row().w_fill().gap(6).justify_center()
                    };
                    footer.children(|ui| {
                        let mut b = ui
                            .button("")
                            .icon(IconName::Globe)
                            .icon_only()
                            .tooltip(tr("切换界面语言"));
                        b = b.ghost();
                        if b.clicked() {
                            toggle_lang = true;
                        }
                        let mut b = ui
                            .button("")
                            .icon(if dark_now { IconName::Sun } else { IconName::Moon })
                            .icon_only()
                            .tooltip(tr("切换浅色 / 深色主题"));
                        b = b.ghost();
                        if b.clicked() {
                            toggle_theme = true;
                        }
                        let mut b = ui
                            .button("")
                            .icon(if collapsed {
                                IconName::Sidebar
                            } else {
                                IconName::SidebarCollapsed
                            })
                            .icon_only()
                            .tooltip(if collapsed {
                                tr("展开侧边栏")
                            } else {
                                tr("折叠侧边栏")
                            });
                        b = b.ghost();
                        if b.clicked() {
                            self.sidebar_collapsed = !self.sidebar_collapsed;
                            ui::save_sidebar(self.sidebar_collapsed);
                        }
                    });
                });

            // —— 右侧主区域 ——
            ui.column()
                .w_fill()
                .h_fill()
                .px(16)
                .pb(16)
                .pt(10)
                .gap(12)
                .children(|ui| {
                    let maximized = ui.window_maximized();
                    let title = match self.page {
                        Page::Workbench => tr("工作台"),
                        Page::Settings => tr("设置"),
                        Page::Stats => tr("统计"),
                        Page::About => tr("关于"),
                    };
                    ui.row()
                        .w_fill()
                        .gap(8)
                        .items_center()
                        .drag_window()
                        .children(|ui| {
                            ui.heading(title);
                            ui.spacer();
                            if ui.button("─").ghost().clicked() {
                                ui.minimize_window();
                            }
                            let max_label = if maximized { "❐" } else { "□" };
                            if ui.button(max_label).ghost().clicked() {
                                ui.set_window_maximized(!maximized);
                            }
                            if ui.button("✕").ghost().clicked() {
                                ui.request_close();
                            }
                        });

                    match self.page {
                        Page::Workbench => {
                            if let Some(file) =
                                self.wb.view(ui, &self.st.model_dir, self.st.threads)
                            {
                                self.page = Page::Settings;
                                self.st.start_download(&file, waker.clone());
                            }
                        }
                        Page::Settings => {
                            self.st.view(ui, &waker);
                        }
                        Page::Stats => {
                            self.stats.view(ui);
                        }
                        Page::About => {
                            about::view(ui);
                        }
                    }
                });
        });

        if toggle_lang {
            let en = !i18n::is_en();
            i18n::set_en(en);
            ui::save_language(if en { "en" } else { "zh" });
            // 托盘菜单文案需要随语言重建
            self.tray = None;
            self.tray_rx = None;
            self.tray_failed = false;
            ui.waker().wake();
        }

        if toggle_theme {
            let dark = ui.theme().is_dark();
            let next = if dark { "light" } else { "dark" };
            ui.set_appearance(if next == "dark" {
                Appearance::Dark
            } else {
                Appearance::Light
            });
            self.theme = Some(next.to_string());
            ui::save_theme(self.theme.as_deref());
        }

        if let Some((msg, danger)) = self.toast.take() {
            if danger {
                ui.toast(msg).danger();
            } else {
                ui.toast(msg).success();
            }
        }
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        if !self.listener_started {
            self.listener_started = true;
            crate::single::start_listener(self.show_flag.clone(), app.waker());
        }
        if self.show_flag.swap(false, Ordering::SeqCst) {
            app.show_window(Window::MAIN);
            app.focus_window(Window::MAIN);
        }
        if self.tray.is_none() && !self.tray_failed {
            self.tray_failed = !self.init_tray(app.waker());
        }

        // 托盘图标点击与右键菜单
        let events: Vec<TrayEv> = match &self.tray_rx {
            Some(rx) => rx.try_iter().collect(),
            None => Vec::new(),
        };
        for ev in events {
            match ev {
                TrayEv::Show => {
                    app.show_window(Window::MAIN);
                    app.focus_window(Window::MAIN);
                }
                TrayEv::Settings => {
                    self.page = Page::Settings;
                    app.show_window(Window::MAIN);
                    app.focus_window(Window::MAIN);
                }
                TrayEv::Quit => {
                    self.tray = None;
                    self.tray_rx = None;
                    app.quit();
                    return;
                }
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
