#![windows_subsystem = "windows"]
#![allow(non_snake_case)]

mod app;
mod avatar;
mod card;
mod config;
mod gdiplus;
mod icon;
mod settings;
mod toast;
mod update;
mod wake;
mod watcher;
mod winutil;

use std::cell::RefCell;
use std::rc::Rc;

use config::{log, Config};

fn main() {
    let args: Vec<String> = std::env::args().collect();

    toast::init_gdi();

    if args.len() >= 3 && args[1] == "--preview" {
        // 渲染一张卡片到 PNG，用于检查外观；尺寸读当前配置，跟真实弹窗一致
        let _ = args.get(3);
        let cfg = Config::load();
        let style = card::CardStyle {
            width: cfg.width(),
            height: cfg.height(),
            radius: cfg.radius(),
            avatar_radius: cfg.avatar_radius(),
            theme: 1,
        };
        let c = card::Card {
            contact: "veacon/WechatNotify".into(),
            message: "Github点个小星星，需要你的支持".into(),
            time: "16:07".into(),
            unread: 3,
            avatar: None,
        };
        if let Some(bmp) = card::render(toast::family(), style, &c, false) {
            bmp.save_png_straight(&args[2]);
        }
        return;
    }

    if args.len() >= 3 && args[1] == "--icon" {
        icon::render_icon_png(256, &args[2]);
        return;
    }

    if args.iter().any(|a| a == "--uia") {
        unsafe { watcher::dump_tree() };
        return;
    }

    if winutil::already_running() {
        log("已有实例在运行，退出");
        return;
    }

    let cfg = Rc::new(RefCell::new(Config::load()));
    log(&format!("启动，托盘就绪，版本 {}", winutil::ver_str()));

    let run_test = args.iter().any(|a| a == "--test");
    let open_settings = args.iter().any(|a| a == "--settings");
    let code = app::run(cfg, run_test, open_settings);
    std::process::exit(code);
}
