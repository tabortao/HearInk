//! 单实例：重复启动时，第二次启动会通知已运行的实例显示主窗口，然后自行退出。
//!
//! 用一个只监听本机回环地址的 TCP 端口作为单实例标记：第一个实例启动后监听该端口，
//! 之后的实例连接它并发送 `show`，监听线程收到后唤醒界面，把窗口显示并聚焦到前台。

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use cpui::Waker;

/// 单实例端口（本机回环地址）。
const PORT: u16 = 47823;

/// 若已有实例在运行，通知它显示主窗口并返回 `true`；否则返回 `false`。
pub fn notify_running() -> bool {
    let addr = ([127, 0, 0, 1], PORT).into();
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(300)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
    if stream.write_all(b"show").is_err() {
        return false;
    }
    let _ = stream.flush();
    let mut buf = [0u8; 4];
    matches!(stream.read(&mut buf), Ok(n) if n >= 2 && &buf[..2] == b"ok")
}

/// 启动监听线程：每次收到 `show` 就把 `show_flag` 置为 true 并唤醒界面。
pub fn start_listener(show_flag: Arc<AtomicBool>, waker: Waker) {
    std::thread::spawn(move || {
        let Ok(listener) = TcpListener::bind(("127.0.0.1", PORT)) else {
            return;
        };
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else {
                continue;
            };
            let mut buf = [0u8; 8];
            let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
            let _ = stream.read(&mut buf);
            let _ = stream.write_all(b"ok");
            let _ = stream.flush();
            show_flag.store(true, Ordering::SeqCst);
            waker.wake();
        }
    });
}
