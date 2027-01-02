//! 应用根组件：顶部导航 + 工作台 / 设置页切换，负责线程消息汇合、Toast 与系统托盘。

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, channel};

use cpui::{App, AppControl, Appearance, Bitmap, IconName, ToastPosition, Ui, Waker, Window};
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::ui::i18n::{self, tr};
use crate::ui::tts::TtsPage;
use crate::ui::voice_history::VoiceHistory;
use crate::ui::voice_settings::VoiceUi;
use crate::ui::voice_window::Overlay;
use crate::ui::{self, Settings, Stats, Workbench, about, is_audio_path};
use crate::voice;
use crate::voice::hotkey::{self, Hotkey};

#[derive(PartialEq, Clone, Copy)]
enum Page {
    Workbench,
    Tts,
    Settings,
    Stats,
    About,
}

/// 托盘事件：由托盘回调线程转发，在 `update` 中处理。
enum TrayEv {
    Show,
    Settings,
    Voice,
    StopTts,
    Quit,
}

pub struct HearInk {
    page: Page,
    wb: Workbench,
    vh: VoiceHistory,
    st: Settings,
    stats: Stats,
    toast: Option<(String, bool)>,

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

    // —— 全局语音输入 ——
    /// 常驻的采集 + 识别服务
    voice: Option<voice::Service>,
    /// 服务与设置页共享的浮窗状态（常驻，服务未启动时也可读）
    voice_shared: Arc<voice::Shared>,
    /// 设置页的语音输入状态
    voice_ui: VoiceUi,
    /// 键盘钩子事件
    vkey_rx: Receiver<hotkey::KeyEv>,
    /// 快捷键录制通道（重建时复用）
    #[allow(dead_code)]
    vrec_tx: Sender<Hotkey>,
    /// 键盘钩子线程
    #[allow(dead_code)]
    vhotkey: Option<hotkey::Listener>,
    /// 是否处于「录制快捷键」状态
    vrecording: Arc<AtomicBool>,
    /// 首帧 ui() 拿到的 Waker 存这里，供键盘钩子线程唤醒界面
    vkey_wake: Arc<Mutex<Option<Waker>>>,
    /// 浮窗波浪动画
    overlay: Overlay,
    /// 浮窗窗口已打开
    overlay_open: bool,
    /// 浮窗已设样式与位置
    overlay_styled: bool,
    /// 浮窗上次保存的位置（None 为屏幕底部居中）
    overlay_pos: Option<(f32, f32)>,
    /// 本帧放置/拖动后的位置基准
    overlay_anchor: Option<(f32, f32)>,
    /// 浮窗位置被拖动过，结束录音时写回配置
    overlay_pos_dirty: bool,
    /// 自动模式：正在录音
    auto_active: bool,
    /// 按住说话：等待长按阈值
    ptt_pending: Option<std::time::Instant>,
    /// 按住说话：已开始录音
    ptt_active: bool,
    /// 语音快捷键当前是否处于按下状态（防按键重复触发）
    hotkey_held: bool,
    /// 可用麦克风列表
    voice_devices: Vec<String>,

    // —— 语音合成 ——
    /// 「语音合成」页面状态
    tts_page: TtsPage,
    /// 划词朗读全局热键（None 为禁用）
    tts_hotkey: Option<Hotkey>,
    /// 划词朗读热键当前是否按下（防重复触发）
    tts_held: bool,
    /// 默认音色代号
    tts_voice: String,
    /// 默认语速
    tts_speed: f32,
    /// 上次重新读取 TTS 配置的时间
    tts_prefs_at: std::time::Instant,
}

impl Default for HearInk {
    fn default() -> Self {
        Self::new()
    }
}

impl HearInk {
    pub fn new() -> Self {
        let cfg = ui::load_config();
        i18n::set_en(cfg.language.as_deref() == Some("en"));
        let icon = Bitmap::from_png(include_bytes!("../assets/icon.png")).ok();
        let theme = cfg.theme.clone();
        let sidebar_collapsed = cfg.sidebar_collapsed.unwrap_or(false);
        let overlay_pos = cfg
            .voice_overlay_x
            .zip(cfg.voice_overlay_y);

        let (vkey_tx, vkey_rx) = channel::<hotkey::KeyEv>();
        let (vrec_tx, vrec_rx) = channel::<Hotkey>();
        let vrec_rx = Arc::new(Mutex::new(vrec_rx));
        let vrecording = Arc::new(AtomicBool::new(false));
        let vkey_wake: Arc<Mutex<Option<Waker>>> = Arc::new(Mutex::new(None));
        let vhotkey = {
            let slot = vkey_wake.clone();
            let wake = Arc::new(move || {
                if let Ok(g) = slot.lock() && let Some(w) = g.as_ref() {
                    w.wake();
                }
            });
            hotkey::spawn(vkey_tx, vrec_tx.clone(), vrecording.clone(), wake).ok()
        };
        let voice_ui = VoiceUi::new(&cfg, vrec_rx.clone());
        let voice_devices = voice::capture::input_devices();
        let voice_shared = voice::Shared::new();
        let tts_voice = cfg.tts_voice.clone().unwrap_or_default();
        let tts_speed = cfg
            .tts_speed
            .unwrap_or(crate::tts::DEFAULT_SPEED);
        let tts_hotkey_spec = cfg
            .tts_hotkey
            .clone()
            .unwrap_or_else(|| "Ctrl+Alt+S".to_string());
        let tts_hotkey = if tts_hotkey_spec.trim().is_empty() {
            None
        } else {
            hotkey::parse(tts_hotkey_spec.trim())
        };
        let mut me = Self {
            page: Page::Workbench,
            wb: Workbench::new(),
            tts_page: TtsPage::new(),
            vh: VoiceHistory::new(),
            st: Settings::new(cfg, vrec_rx),
            stats: Stats::load(),
            toast: None,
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
            voice: None,
            voice_shared,
            voice_ui,
            vkey_rx,
            vrec_tx,
            vhotkey,
            vrecording,
            vkey_wake,
            overlay: Overlay::new(),
            overlay_open: false,
            overlay_styled: false,
            overlay_pos,
            overlay_anchor: None,
            overlay_pos_dirty: false,
            auto_active: false,
            ptt_pending: None,
            ptt_active: false,
            hotkey_held: false,
            voice_devices,
            tts_hotkey,
            tts_held: false,
            tts_voice,
            tts_speed,
            tts_prefs_at: std::time::Instant::now(),
        };
        let _ = &mut me.voice_ui;
        me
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
        let voice = MenuItem::with_id("voice", tr("启用 / 停用语音输入"), true, None);
        let stop_tts = MenuItem::with_id("stop_tts", tr("停止朗读"), true, None);
        let quit = MenuItem::with_id("quit", tr("退出"), true, None);
        let _ = menu.append(&show);
        let _ = menu.append(&settings);
        let _ = menu.append(&voice);
        let _ = menu.append(&stop_tts);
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
                "voice" => TrayEv::Voice,
                "stop_tts" => TrayEv::StopTts,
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
    fn start_voice(&mut self, waker: Waker) {
        if self.voice.is_some() {
            return;
        }
        let cfg = self.voice_ui.to_voice_settings(self.st.threads as usize);
        match voice::Service::start_with(cfg, self.st.model_dir.clone(), waker, self.voice_shared.clone()) {
            Ok(s) => self.voice = Some(s),
            Err(e) => self.toast = Some((format!("语音输入启动失败：{e}"), true)),
        }
    }

    fn restart_voice(&mut self, waker: Waker) {
        self.voice = None;
        self.hotkey_held = false;
        if self.voice_ui.enabled {
            self.start_voice(waker);
        }
    }

    fn render_overlay(&mut self, ui: &mut Ui<'_>) {
        if !self.overlay_styled {
            self.overlay_styled = true;
            style_no_activate(ui);
            let placed = place_overlay(ui, self.overlay_pos);
            self.overlay_anchor = Some(placed);
        } else if let Some(anchor) = self.overlay_anchor {
            // 用户拖动浮窗后系统会移动窗口，读取新坐标并记下来
            if let Some(p) = ui.window_position()
                && ((p.0 - anchor.0).abs() > 1.5 || (p.1 - anchor.1).abs() > 1.5)
            {
                self.overlay_pos = Some(p);
                self.overlay_anchor = Some(p);
                self.overlay_pos_dirty = true;
            }
        }
        if let Some(svc) = &self.voice {
            self.overlay.view(ui, &svc.shared, self.voice_ui.preview);
        }
    }

    fn begin_voice(&mut self, app: &mut AppControl<'_>) {
        if self.voice.is_none() {
            self.start_voice(app.waker());
        }
        let cfg = self.voice_ui.to_voice_settings(self.st.threads as usize);
        if let Some(s) = &self.voice {
            s.begin(cfg);
        }
        app.open_window(Window::named("voice"), overlay_options());
        self.overlay_open = true;
    }

    fn finish_voice(&mut self) {
        if let Some(s) = &self.voice {
            s.end();
        }
    }

    fn end_overlay(&mut self, app: &mut AppControl<'_>) {
        if self.overlay_open {
            app.hide_window(Window::named("voice"));
            self.overlay_open = false;
        }
        self.overlay_styled = false;
        self.overlay_anchor = None;
        if self.overlay_pos_dirty {
            self.overlay_pos_dirty = false;
            ui::save_overlay_pos(self.overlay_pos);
        }
    }

    fn toggle_auto(&mut self, app: &mut AppControl<'_>) {
        if self.auto_active {
            self.finish_voice();
            self.auto_active = false;
        } else {
            self.begin_voice(app);
            self.auto_active = true;
        }
    }

    fn voice_active(&self) -> bool {
        self.auto_active || self.ptt_active || self.overlay_open
    }

    /// 重新读取配置里的 TTS 默认音色、语速与划词朗读热键。
    fn reload_tts_prefs(&mut self) {
        if self.tts_prefs_at.elapsed() < std::time::Duration::from_secs(1) {
            return;
        }
        self.tts_prefs_at = std::time::Instant::now();
        let cfg = ui::load_config();
        self.tts_voice = cfg.tts_voice.unwrap_or_default();
        self.tts_speed = cfg.tts_speed.unwrap_or(crate::tts::DEFAULT_SPEED);
        let spec = cfg
            .tts_hotkey
            .unwrap_or_else(|| "Ctrl+Alt+S".to_string());
        self.tts_hotkey = if spec.trim().is_empty() {
            None
        } else {
            hotkey::parse(spec.trim())
        };
    }

    fn handle_voice(&mut self, app: &mut AppControl<'_>) {
        let kevs: Vec<hotkey::KeyEv> = self.vkey_rx.try_iter().collect();
        for ev in kevs {
            match ev {
                hotkey::KeyEv::Esc => {
                    if self.voice_active() && let Some(s) = &self.voice {
                        s.cancel();
                    }
                }
                hotkey::KeyEv::Combo(ev, down) => {
                    // 全局划词朗读热键
                    if let Some(hk) = self.tts_hotkey {
                        if down {
                            if !self.tts_held && hk.matches_down(&ev) {
                                self.tts_held = true;
                                if crate::tts::is_active() {
                                    crate::tts::stop();
                                } else {
                                    let dir = self.st.model_dir.clone();
                                    let voice = self.tts_voice.clone();
                                    let speed = self.tts_speed;
                                    std::thread::spawn(move || {
                                        match crate::tts::selection::capture_selected_text() {
                                            Ok(text) => {
                                                let pack = crate::models::tts_voice_file(&voice)
                                                    .or_else(|| {
                                                        crate::models::tts_voice_file(
                                                            crate::tts::DEFAULT_VOICE,
                                                        )
                                                    });
                                                if let Some(p) = pack
                                                    && !dir.join(p.file).exists()
                                                {
                                                    crate::tts::set_notice(
                                                        crate::ui::i18n::t(
                                                            "缺少音色模型 {}，请先在设置页下载",
                                                            &[p.file],
                                                        ),
                                                        true,
                                                    );
                                                    crate::tts::wake();
                                                    return;
                                                }
                                                crate::tts::speak(&text, &dir, &voice, speed);
                                            }
                                            Err(e) => {
                                                crate::tts::set_notice(e, true);
                                                crate::tts::wake();
                                            }
                                        }
                                    });
                                }
                            }
                        } else if hk.releases(&ev) {
                            self.tts_held = false;
                        }
                    }
                    if !self.voice_ui.enabled {
                        self.hotkey_held = false;
                        continue;
                    }
                    let hk = self.voice_ui.hotkey;
                    if down {
                        if self.hotkey_held || !hk.matches_down(&ev) {
                            continue;
                        }
                        self.hotkey_held = true;
                        match self.voice_ui.mode {
                            voice::TriggerMode::Auto => self.toggle_auto(app),
                            voice::TriggerMode::PushToTalk => {
                                self.ptt_pending = Some(std::time::Instant::now());
                                self.ptt_active = false;
                            }
                        }
                    } else if hk.releases(&ev) {
                        self.hotkey_held = false;
                        if self.voice_ui.mode == voice::TriggerMode::PushToTalk {
                            if self.ptt_active {
                                self.finish_voice();
                                self.ptt_active = false;
                                self.ptt_pending = None;
                            } else {
                                // 未达到长按阈值就松开：取消等待，不触发录音
                                self.ptt_pending = None;
                            }
                        }
                    }
                }
            }
        }
        if let Some(t0) = self.ptt_pending
            && !self.ptt_active
            && t0.elapsed().as_millis() as u32 >= self.voice_ui.hold_ms
        {
            self.begin_voice(app);
            self.ptt_active = true;
        }
        let evs: Vec<voice::Event> = match &self.voice {
            Some(s) => s.events.try_iter().collect(),
            None => Vec::new(),
        };
        for ev in evs {
            match ev {
                voice::Event::Done { text, elapsed } => {
                    if text.trim().is_empty() {
                        self.toast = Some((tr("没有识别到语音内容"), true));
                    } else {
                        let restore = self.voice_ui.restore_clipboard;
                        let t2 = text.clone();
                        std::thread::spawn(move || {
                            let _ = voice::paste::commit(&t2, restore);
                        });
                        self.vh.items = voice::history::push(&text);
                        self.stats.record_voice(
                            &self.voice_ui.lang,
                            text.chars().count() as u64,
                            elapsed,
                        );
                        self.toast = Some((
                            format!("{}（{} 秒）", tr("已粘贴识别结果"), elapsed.round() as i64),
                            false,
                        ));
                    }
                    self.auto_active = false;
                    self.ptt_active = false;
                    self.ptt_pending = None;
                    self.end_overlay(app);
                }
                voice::Event::Cancelled => {
                    self.auto_active = false;
                    self.ptt_active = false;
                    self.ptt_pending = None;
                    self.end_overlay(app);
                }
                voice::Event::Error(m) => {
                    self.toast = Some((m, true));
                    self.auto_active = false;
                    self.ptt_active = false;
                    self.ptt_pending = None;
                    self.end_overlay(app);
                }
                _ => {}
            }
        }
    }
}

impl App for HearInk {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let waker = ui.waker();
        if let Ok(mut g) = self.vkey_wake.lock() && g.is_none() {
            *g = Some(waker.clone());
            let slot = self.vkey_wake.clone();
            crate::tts::set_waker(Arc::new(move || {
                if let Ok(g) = slot.lock() && let Some(w) = g.as_ref() {
                    w.wake();
                }
            }));
        }
        if ui.window() == Window::named("voice") {
            self.render_overlay(ui);
            return;
        }
        let _ = &self.vrecording;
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
        if let Some(n) = crate::tts::take_notice() {
            self.toast = Some(n);
        }
        for st in crate::tts::take_stats() {
            self.stats.record_tts(&st.voice, st.chars, st.secs, st.export);
        }
        if self.page != Page::Settings {
            self.st.cancel_tts_recording();
        }

        // 拖入文件：音频进工作台，.txt / .md 进语音合成
        let dropped: Vec<std::path::PathBuf> = ui.dropped_files().to_vec();
        if !dropped.is_empty() {
            if let Some(path) = dropped.iter().find(|p| is_audio_path(p)).cloned() {
                self.page = Page::Workbench;
                self.wb.load_file(path, waker.clone());
            } else if let Some(path) = dropped
                .iter()
                .find(|p| {
                    p.extension()
                        .and_then(|e| e.to_str())
                        .map(|e| {
                            let e = e.to_ascii_lowercase();
                            e == "txt" || e == "md"
                        })
                        .unwrap_or(false)
                })
                .cloned()
            {
                self.page = Page::Tts;
                match self.tts_page.load_file(&path) {
                    Ok(()) => {}
                    Err(e) => self.toast = Some((e, true)),
                }
            } else {
                self.toast = Some((
                    tr("拖入的文件不是支持的音频 / 视频或文本格式"),
                    true,
                ));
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
                    let items: [(Page, String, IconName); 5] = [
                        (Page::Workbench, tr("工作台"), IconName::Mic),
                        (Page::Tts, tr("语音合成"), IconName::Volume),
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
                        Page::Tts => tr("语音合成"),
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
                        Page::Tts => {
                            if let Some(file) = self.tts_page.view(ui, &self.st.model_dir) {
                                self.page = Page::Settings;
                                self.st.tab = crate::ui::settings::SettingsTab::Tts;
                                self.st.start_download(&file, waker.clone());
                            }
                        }
                        Page::Settings => {
                            let shared = self.voice_shared.clone();
                            let v = Some((
                                &mut self.voice_ui,
                                self.voice_devices.as_slice(),
                                shared.as_ref(),
                            ));
                            self.st.view(ui, &waker, v);
                        }
                        Page::Stats => {
                            self.stats.view(ui, &mut self.vh, &self.st.model_dir);
                        }
                        Page::About => {
                            about::view(ui);
                        }
                    }
                });
        });

        if self.voice_ui.dirty {
            self.voice_ui.dirty = false;
            self.voice_ui.save();
        }
        if self.voice_ui.restart {
            self.voice_ui.restart = false;
            self.restart_voice(ui.waker());
        }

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
        if self.voice_ui.enabled && self.voice.is_none() {
            self.start_voice(app.waker());
        }
        self.reload_tts_prefs();
        self.handle_voice(app);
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
                TrayEv::Voice => {
                    self.voice_ui.enabled = !self.voice_ui.enabled;
                    self.voice_ui.save();
                    self.restart_voice(app.waker());
                    let msg = if self.voice_ui.enabled {
                        tr("语音输入已启用")
                    } else {
                        tr("语音输入已停用")
                    };
                    self.toast = Some((msg, false));
                }
                TrayEv::StopTts => {
                    crate::tts::stop();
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

fn overlay_options() -> cpui::Options {
    cpui::Options::new("HearInk")
        .size(240, 56)
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
}

/// 把浮窗放到保存的位置；没有保存或已不在屏幕内时，默认放在主屏底部居中。
fn place_overlay(ui: &mut Ui<'_>, saved: Option<(f32, f32)>) -> (f32, f32) {
    let area = ui
        .window_monitor()
        .map(|m| m.work_area)
        .or_else(|| ui.monitors().iter().find(|m| m.primary).map(|m| m.work_area));
    let (x, y) = match area {
        Some(wa) => {
            if let Some((sx, sy)) = saved {
                let on_screen = ui
                    .monitors()
                    .iter()
                    .any(|m| m.work_area.contains(sx, sy));
                if on_screen {
                    (sx, sy)
                } else {
                    (wa.x + (wa.w - 240.0) * 0.5, wa.y + wa.h - 56.0 - 72.0)
                }
            } else {
                (wa.x + (wa.w - 240.0) * 0.5, wa.y + wa.h - 56.0 - 72.0)
            }
        }
        None => (0.0, 0.0),
    };
    ui.set_window_position(x, y);
    (x, y)
}

fn style_no_activate(ui: &mut Ui<'_>) {
    #[cfg(windows)]
    {
        use cpui::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(handle) = ui.window_handle()
            && let RawWindowHandle::Win32(w) = handle.as_raw()
        {
            let hwnd = w.hwnd.get() as *mut core::ffi::c_void;
            unsafe {
                use windows_sys::Win32::UI::WindowsAndMessaging::{
                    GWL_EXSTYLE, GetWindowLongPtrW, SetWindowLongPtrW, WS_EX_NOACTIVATE,
                    WS_EX_TOOLWINDOW,
                };
                let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
                let add = (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW) as isize;
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | add);
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = ui;
    }
}
