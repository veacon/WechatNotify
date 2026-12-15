//! 配置读写（与旧版 Python 共用 %APPDATA%\WeChatIsland\config.json）

use std::path::PathBuf;

pub const APP_TITLE: &str = "微信通知";
pub const APP_ID: &str = "WeChatIsland";

pub fn data_dir() -> PathBuf {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| {
        std::env::var("USERPROFILE").unwrap_or_else(|_| ".".into())
    });
    let d = PathBuf::from(base).join(APP_ID);
    let _ = std::fs::create_dir_all(&d);
    d
}

pub fn log_path() -> PathBuf {
    data_dir().join("island.log")
}

pub fn log(msg: &str) {
    use std::io::Write;
    let path = log_path();
    // 简单轮转：超过 512KB 就截断
    if let Ok(meta) = std::fs::metadata(&path) {
        if meta.len() > 512 * 1024 {
            let _ = std::fs::remove_file(&path);
        }
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let now = timestamp();
        let _ = writeln!(f, "{} [INFO] {}", now, msg);
    }
}

pub fn timestamp() -> String {
    let st = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:02}:{:02}:{:02}", st.wHour, st.wMinute, st.wSecond)
}

/// 时分（卡片右上角的时间）
pub fn hhmm() -> String {
    let st = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:02}:{:02}", st.wHour, st.wMinute)
}

#[derive(Clone)]
pub struct Config {
    pub path: PathBuf,
    pub value: serde_json::Value,
}

impl Config {
    pub fn load() -> Self {
        let path = data_dir().join("config.json");
        let value = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .unwrap_or_else(|| serde_json::json!({}));
        let mut cfg = Self { path, value };
        if !cfg.value.is_object() {
            cfg.value = serde_json::json!({});
        }
        // 老版本可能残留的字段
        if cfg.value.get("merge_same_sender").is_some() {
            if let Some(o) = cfg.value.as_object_mut() {
                o.remove("merge_same_sender");
            }
        }
        if !cfg.path.exists() {
            cfg.save();
        }
        cfg
    }

    pub fn save(&self) {
        if let Ok(s) = serde_json::to_string_pretty(&self.value) {
            let _ = std::fs::write(&self.path, s);
        }
    }

    fn set(&mut self, k: &str, v: serde_json::Value) {
        if let Some(o) = self.value.as_object_mut() {
            o.insert(k.to_string(), v);
        }
        self.save();
    }

    pub fn i32_of(&self, k: &str, def: i32) -> i32 {
        self.value.get(k).and_then(|v| v.as_i64()).map(|v| v as i32).unwrap_or(def)
    }

    pub fn f32_of(&self, k: &str, def: f32) -> f32 {
        self.value.get(k).and_then(|v| v.as_f64()).map(|v| v as f32).unwrap_or(def)
    }

    pub fn bool_of(&self, k: &str, def: bool) -> bool {
        self.value.get(k).and_then(|v| v.as_bool()).unwrap_or(def)
    }

    pub fn str_of(&self, k: &str, def: &str) -> String {
        self.value.get(k).and_then(|v| v.as_str()).map(|s| s.to_string()).unwrap_or_else(|| def.to_string())
    }

    pub fn set_i32(&mut self, k: &str, v: i32) { self.set(k, serde_json::json!(v)); }
    pub fn set_f32(&mut self, k: &str, v: f32) { self.set(k, serde_json::json!(v)); }
    pub fn set_bool(&mut self, k: &str, v: bool) { self.set(k, serde_json::json!(v)); }
    pub fn set_str(&mut self, k: &str, v: &str) { self.set(k, serde_json::json!(v)); }

    /// 自定义弹出位置 [x, y]（卡片本体左上角）
    pub fn toast_pos(&self) -> Option<(i32, i32)> {
        let v = self.value.get("toast_pos")?;
        let arr = v.as_array()?;
        if arr.len() != 2 {
            return None;
        }
        Some((arr[0].as_i64()? as i32, arr[1].as_i64()? as i32))
    }

    pub fn set_toast_pos(&mut self, pos: Option<(i32, i32)>) {
        let v = match pos {
            Some((x, y)) => serde_json::json!([x, y]),
            None => serde_json::Value::Null,
        };
        self.set("toast_pos", v);
    }

    // ---- 常用取值
    pub fn width(&self) -> i32 { self.i32_of("toast_width", 320).clamp(240, 900) }
    pub fn height(&self) -> i32 { self.i32_of("toast_height", 72).clamp(64, 260) }
    pub fn radius(&self) -> f32 { self.f32_of("toast_radius", 16.0).clamp(0.0, 40.0) }
    pub fn avatar_radius(&self) -> f32 { self.f32_of("toast_avatar_radius", 6.0).clamp(0.0, 24.0) }
    pub fn duration(&self) -> i32 { self.i32_of("toast_duration", 5).clamp(1, 60) }
    pub fn max_stack(&self) -> i32 { self.i32_of("toast_max_stack", 4).clamp(1, 12) }
    pub fn gap(&self) -> i32 { self.i32_of("toast_gap", 0).clamp(0, 60) }
    pub fn corner(&self) -> String { self.str_of("toast_corner", "top_right") }

    /// 0 = 微信风格，1 = macOS 通知风格
    pub fn theme(&self) -> i32 { self.i32_of("toast_theme", 0).clamp(0, 1) }
    pub fn poll_interval(&self) -> f32 { self.f32_of("poll_interval", 1.0).clamp(0.3, 10.0) }
    pub fn ignore_groups(&self) -> bool { self.bool_of("ignore_groups", true) }
    pub fn ignore_muted(&self) -> bool { self.bool_of("ignore_muted", true) }
    pub fn wake_accessibility(&self) -> bool { self.bool_of("wake_accessibility", true) }

    /// 下载/更新是否走 GitHub 加速前缀
    pub fn use_proxy(&self) -> bool { self.bool_of("use_gh_proxy", true) }

    /// 加速前缀，确保以 / 结尾
    pub fn proxy_prefix(&self) -> String {
        let s = self.str_of("gh_proxy_prefix", "https://ghfast.top/");
        if s.is_empty() || s.ends_with('/') {
            s
        } else {
            format!("{}/", s)
        }
    }

    pub fn should_ignore(&self, contact: &str) -> bool {
        let defaults = vec!["服务号", "订阅号", "公众号", "微信团队", "微信支付", "折叠的聊天"];
        let list: Vec<String> = self
            .value
            .get("ignore_keywords")
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
            .unwrap_or_else(|| defaults.iter().map(|s| s.to_string()).collect());
        list.iter().any(|kw| !kw.is_empty() && contact.contains(kw.as_str()))
    }
}