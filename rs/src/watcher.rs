//! 监听微信 4.x 会话列表（UI Automation），发现新消息就发卡片给 UI 线程
#![allow(non_snake_case)]

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::core::{Interface, BSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, TreeScope_Children, TreeScope_Descendants,
};

use crate::card::Card;
use crate::config::{log, Config};
use crate::winutil;

/// 暂停截止时间（unix 秒），0 = 未暂停
pub static PAUSED_UNTIL: AtomicU64 = AtomicU64::new(0);

static RX: OnceLock<Mutex<Receiver<Card>>> = OnceLock::new();

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn paused() -> bool {
    let until = PAUSED_UNTIL.load(Ordering::Relaxed);
    until > 0 && now_secs() < until
}

pub fn set_paused(secs: Option<u64>) {
    match secs {
        Some(s) => PAUSED_UNTIL.store(now_secs() + s, Ordering::Relaxed),
        None => PAUSED_UNTIL.store(0, Ordering::Relaxed),
    }
}

/// UI 线程每帧取走待弹的卡片
pub fn poll_incoming() -> Vec<Card> {
    let mut out = Vec::new();
    if let Some(rx) = RX.get() {
        if let Ok(rx) = rx.lock() {
            while let Ok(c) = rx.try_recv() {
                out.push(c);
            }
        }
    }
    out
}

struct Row {
    contact: String,
    message: String,
    time: String,
    unread: i32,
    muted: bool,
    sender: Option<String>,
}

fn is_time_line(ln: &str) -> bool {
    // 16:07 / 上午 9:30 / 昨天 / 星期一 / 2026/12/11 / 12/11
    if ln.contains(':') && ln.len() <= 8 {
        let head = ln.split(':').next().unwrap_or("");
        if !head.is_empty() && head.chars().all(|c| c.is_ascii_digit()) {
            return true;
        }
    }
    for kw in ["昨天", "前天", "星期", "上午", "下午"] {
        if ln.starts_with(kw) {
            return true;
        }
    }
    if ln.len() <= 10
        && ln.contains('/')
        && ln.chars().all(|c| c.is_ascii_digit() || c == '/')
    {
        return true;
    }
    false
}

fn unread_of(ln: &str) -> Option<i32> {
    let t = ln.trim();
    let inner = t.strip_prefix('[')?.strip_suffix("条]")?;
    if inner.is_empty() {
        return None;
    }
    inner.parse::<i32>().ok()
}

fn parse_cell(raw: &str) -> Option<Row> {
    let text = raw.replace('\r', "");
    let lines: Vec<String> = text
        .split('\n')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if lines.is_empty() {
        return None;
    }
    let contact = lines[0].clone();
    let mut unread = 0;
    let mut time = String::new();
    let mut muted = false;
    let mut msg_parts: Vec<String> = Vec::new();
    for ln in &lines[1..] {
        if let Some(n) = unread_of(ln) {
            unread = n;
            continue;
        }
        if ln == "消息免打扰" {
            muted = true;
            continue;
        }
        if time.is_empty() && is_time_line(ln) {
            time = ln.clone();
            continue;
        }
        msg_parts.push(ln.clone());
    }
    let mut message = msg_parts.join(" ").trim().to_string();
    if message.starts_with("[草稿]") {
        message = message.replacen("[草稿]", "", 1).trim().to_string();
    }
    // 群消息预览：「发送者: 内容」
    let mut sender = None;
    if let Some(pos) = message.find(": ") {
        let cand = message[..pos].trim().to_string();
        if !cand.is_empty() && cand.chars().count() <= 8 && cand != contact {
            const NOT: &[&str] = &[
                "注意", "提醒", "备注", "时间", "地点", "主题", "标题", "说明", "附件", "链接",
                "文件", "会议", "项目", "内容", "更新", "通知", "重要", "地址", "电话", "回复",
                "答案", "原因", "结果", "ps", "PS",
            ];
            if !NOT.contains(&cand.as_str()) {
                sender = Some(cand);
            }
        }
    }
    Some(Row {
        contact,
        message,
        time,
        unread,
        muted,
        sender,
    })
}

unsafe fn class_of(e: &IUIAutomationElement) -> String {
    e.CurrentClassName().map(|b| b.to_string()).unwrap_or_default()
}

unsafe fn name_of(e: &IUIAutomationElement) -> String {
    e.CurrentName().map(|b: BSTR| b.to_string()).unwrap_or_default()
}

unsafe fn children_of(e: &IUIAutomationElement, uia: &IUIAutomation) -> Vec<IUIAutomationElement> {
    // 微信 4.x 的 mmui 控件只在 raw view 里可见，control view 基本是空的
    let mut out = Vec::new();
    let Ok(walker) = uia.RawViewWalker() else {
        return out;
    };
    let mut cur = walker.GetFirstChildElement(e);
    while let Ok(c) = cur {
        out.push(c.clone());
        if out.len() > 300 {
            break;
        }
        cur = walker.GetNextSiblingElement(&c);
    }
    out
}

/// 广度优先找会话列表
unsafe fn find_session_table(
    root: &IUIAutomationElement,
    uia: &IUIAutomation,
) -> Option<IUIAutomationElement> {
    let mut stack: VecDeque<(IUIAutomationElement, i32)> = VecDeque::new();
    stack.push_back((root.clone(), 0));
    while let Some((node, depth)) = stack.pop_front() {
        if class_of(&node) == "mmui::XTableView" && name_of(&node) == "会话" {
            return Some(node);
        }
        if depth >= 22 {
            continue;
        }
        for c in children_of(&node, uia) {
            stack.push_back((c, depth + 1));
        }
    }
    None
}

unsafe fn rows_of(
    table: &IUIAutomationElement,
    uia: &IUIAutomation,
) -> (Vec<Row>, Vec<IUIAutomationElement>) {
    let cells = children_of(table, uia);
    let mut rows = Vec::new();
    for c in &cells {
        if class_of(c) != "mmui::ChatSessionCell" {
            continue;
        }
        let raw = name_of(c);
        if let Some(r) = parse_cell(&raw) {
            rows.push(r);
        }
    }
    (rows, cells)
}

const COOLDOWN_MS: u128 = 1200;
const DEDUP_SECS: u64 = 90;

pub fn start() {
    let (tx, rx) = channel::<Card>();
    if RX.set(Mutex::new(rx)).is_err() {
        return;
    }
    std::thread::spawn(move || unsafe { run_loop(tx) });
}

unsafe fn run_loop(tx: Sender<Card>) {
    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    let uia: IUIAutomation = match CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) {
        Ok(u) => u,
        Err(e) => {
            log(&format!("UIA 初始化失败 {e}"));
            return;
        }
    };
    log("微信会话监听已启动");

    let mut table: Option<IUIAutomationElement> = None;
    let mut last: HashMap<String, Row> = HashMap::new();
    let mut known_groups: HashSet<String> = load_groups();
    let mut recent: VecDeque<(String, Instant)> = VecDeque::new();
    let mut last_notify: HashMap<String, Instant> = HashMap::new();
    let mut known_contacts: HashSet<String> = HashSet::new();
    let mut first_round = true;
    let mut last_warm = Instant::now();

    loop {
        let c = Config::load();
        let interval = c.poll_interval() as f64;
        std::thread::sleep(Duration::from_millis((interval * 1000.0) as u64));

        if paused() {
            continue;
        }
        let ignore_groups = c.ignore_groups();
        let ignore_muted = c.ignore_muted();

        let hwnd = winutil::find_wechat_hwnd();
        if hwnd.0.is_null() {
            table = None;
            last.clear();
            known_contacts.clear();
            continue;
        }

        // 优先用缓存元素，失效就重新定位
        let mut rows: Vec<Row> = Vec::new();
        let mut cells: Vec<IUIAutomationElement> = Vec::new();
        if let Some(t) = &table {
            let (r, c) = rows_of(t, &uia);
            if !c.is_empty() {
                rows = r;
                cells = c;
            } else {
                table = None;
            }
        }
        if table.is_none() {
            // 微信的 Qt 无障碍开关会被收起，读之前先热写一次让它物化
            if crate::wake::activate(false) {
                log("已激活微信无障碍控件树");
            }
            if let Ok(root) = uia.ElementFromHandle(hwnd) {
                if let Some(t) = find_session_table(&root, &uia) {
                    let (r, c) = rows_of(&t, &uia);
                    rows = r;
                    cells = c;
                    table = Some(t);
                }
            }
        }
        if rows.is_empty() {
            continue;
        }

        // 首次读取只做基线，不弹窗
        if first_round {
            for r in &rows {
                known_contacts.insert(r.contact.clone());
                if r.sender.is_some() {
                    known_groups.insert(r.contact.clone());
                }
                last.insert(r.contact.clone(), clone_row(r));
            }
            save_groups(&known_groups);
            first_round = false;
            log(&format!("已读到 {} 个会话（基线）", rows.len()));
            // 启动时预热头像，顺手把抓不到的原因写进日志
            let (mut ok, mut miss) = (0, 0);
            for (idx, r) in rows.iter().enumerate().take(8) {
                match capture_avatar(hwnd, &cells, idx, &r.contact) {
                    Some(_) => ok += 1,
                    None => miss += 1,
                }
            }
            log(&format!("头像缓存就绪 {ok} 个，未取到 {miss} 个"));
            continue;
        }

        // 微信窗口可见时慢慢把缺的头像补齐（每次最多 2 个，不拖慢轮询）
        if last_warm.elapsed().as_secs() >= 30 {
            last_warm = Instant::now();
            let mut done = 0;
            for (idx, r) in rows.iter().enumerate() {
                if done >= 2 {
                    break;
                }
                if r.contact.is_empty() || crate::avatar::avatar_path(&r.contact).exists() {
                    continue;
                }
                done += 1;
                if let Some(p) = capture_avatar(hwnd, &cells, idx, &r.contact) {
                    log(&format!("补抓头像 {} -> {}", r.contact, p));
                }
            }
        }

        for (idx, r) in rows.iter().enumerate() {
            let prev = last.get(&r.contact);
            let mut fresh = match prev {
                None => r.unread > 0 && idx <= 3,
                Some(p) => {
                    // 上次无未读、这次有未读，一定是新消息
                    if p.unread == 0 && r.unread > 0 {
                        true
                    } else {
                        let msg_changed = r.message.trim() != p.message.trim();
                        let time_changed =
                            !r.time.is_empty() && !p.time.is_empty() && r.time != p.time;
                        let grew = r.unread > p.unread && p.unread > 0;
                        r.unread > 0 && (msg_changed || time_changed || grew)
                    }
                }
            };
            // 学习群聊
            if r.sender.is_some() && known_groups.insert(r.contact.clone()) {
                save_groups(&known_groups);
            }
            if fresh {
                if let Some(t) = last_notify.get(&r.contact) {
                    if t.elapsed().as_millis() < COOLDOWN_MS {
                        fresh = false;
                    }
                }
            }
            if fresh {
                let is_group = r.sender.is_some() || known_groups.contains(&r.contact);
                let skip = (ignore_muted && r.muted)
                    || (ignore_groups && is_group)
                    || c.should_ignore(&r.contact);
                if skip {
                    log(&format!(
                        "跳过 {}：group={} muted={}",
                        r.contact, is_group, r.muted
                    ));
                    fresh = false;
                }
            }
            if fresh {
                let fp = format!("{}\u{1}{}\u{1}{}", r.contact, r.message, r.unread);
                recent.retain(|(k, t)| k != &fp && t.elapsed().as_secs() < DEDUP_SECS);
                if recent.iter().any(|(k, _)| k == &fp) {
                    fresh = false;
                } else {
                    recent.push_back((fp, Instant::now()));
                }
            }
            if fresh {
                last_notify.insert(r.contact.clone(), Instant::now());
                let avatar = capture_avatar(hwnd, &cells, idx, &r.contact);
                let card = Card {
                    contact: r.contact.clone(),
                    message: r.message.clone(),
                    time: if r.time.is_empty() {
                        crate::config::hhmm()
                    } else {
                        r.time.clone()
                    },
                    unread: r.unread.max(1),
                    avatar,
                };
                let _ = tx.send(card);
                log(&format!("新消息 {} · {}", r.contact, r.message));
            }
            last.insert(r.contact.clone(), clone_row(r));
        }
        // 丢弃已消失的会话缓存（防止无限增长）
        if last.len() > 400 {
            last.retain(|k, _| known_contacts.contains(k) || rows.iter().any(|r| &r.contact == k));
        }
    }
}

fn clone_row(r: &Row) -> Row {
    Row {
        contact: r.contact.clone(),
        message: r.message.clone(),
        time: r.time.clone(),
        unread: r.unread,
        muted: r.muted,
        sender: r.sender.clone(),
    }
}

fn groups_path() -> std::path::PathBuf {
    crate::config::data_dir().join("known_groups.json")
}

fn load_groups() -> HashSet<String> {
    let mut out = HashSet::new();
    if let Ok(raw) = std::fs::read_to_string(groups_path()) {
        if let Ok(v) = serde_json::from_str::<Vec<String>>(&raw) {
            out.extend(v);
        }
    }
    out
}

fn save_groups(g: &HashSet<String>) {
    let v: Vec<&String> = g.iter().collect();
    if let Ok(s) = serde_json::to_string(&v) {
        let _ = std::fs::write(groups_path(), s);
    }
}

fn capture_avatar(
    _hwnd: HWND,
    cells: &[IUIAutomationElement],
    idx: usize,
    contact: &str,
) -> Option<String> {
    crate::avatar::grab(cells.get(idx)?, contact)
}
/// 调试：把微信 UIA 树里的 class/name 打出来
pub unsafe fn dump_tree() {
    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).unwrap();
    let hwnd = winutil::find_wechat_hwnd();
    crate::config::log(&format!("dump: hwnd={:?} class={} title={}",
        hwnd.0, winutil::window_class(hwnd), winutil::window_text(hwnd)));
    crate::wake::activate(true);
    std::thread::sleep(Duration::from_millis(400));
    let Ok(root) = uia.ElementFromHandle(hwnd) else { log("ElementFromHandle 失败"); return };
    log(&format!("dump: root class={} name={}", class_of(&root), name_of(&root)));
    let mut stack: VecDeque<(IUIAutomationElement, i32)> = VecDeque::new();
    stack.push_back((root.clone(), 0));
    let mut n = 0;
    while let Some((node, depth)) = stack.pop_front() {
        let cls = class_of(&node);
        let nm = name_of(&node);
        if cls.contains("mmui") || nm == "会话" || cls.contains("Table") {
            log(&format!("dump: {}depth={} class={} name={:?}", " ".repeat(depth as usize * 2), depth, cls,
                nm.chars().take(40).collect::<String>()));
        }
        n += 1;
        if n > 4000 { break; }
        if depth >= 30 { continue; }
        for c in children_of(&node, &uia) {
            stack.push_back((c, depth + 1));
        }
    }
    log(&format!("dump: 遍历节点 {}", n));
    // 再用 Descendants 一次性抓，看看能不能越过碎片化 provider
    if let Ok(cond) = uia.CreateTrueCondition() {
        if let Ok(arr) = root.FindAll(TreeScope_Descendants, &cond) {
            let total = arr.Length().unwrap_or(-1);
            log(&format!("dump: Descendants 数量 {}", total));
            for i in 0..total.min(40) {
                if let Ok(e) = arr.GetElement(i) {
                    log(&format!("dump:   #{} class={} name={:?}", i, class_of(&e),
                        name_of(&e).chars().take(30).collect::<String>()));
                }
            }
        } else {
            log("dump: FindAll Descendants 失败");
        }
    }
}
