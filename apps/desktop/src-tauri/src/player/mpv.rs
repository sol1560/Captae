//! libmpv 的客户端接口：运行时加载（`dlopen`），只声明用到的那几个函数。
//!
//! 不在编译时链接：找不到库时播放器这个功能整个不可用（界面走「这台电脑上没法在这里播放」），应用照常启动。
//! 绑定是照 mpv 的头文件 `client.h`、`render.h`（ISC 许可）自己写的。libmpv 本身是 GPL 版，Captae 是 AGPL-3.0-or-later。

#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::{Path, PathBuf};

#[repr(C)]
pub struct mpv_handle {
    _p: [u8; 0],
}
#[repr(C)]
pub struct mpv_render_context {
    _p: [u8; 0],
}
#[repr(C)]
pub struct mpv_render_param {
    pub kind: c_int,
    pub data: *mut c_void,
}
#[repr(C)]
pub struct mpv_event {
    pub event_id: c_int,
    pub error: c_int,
    pub reply_userdata: u64,
    pub data: *mut c_void,
}
#[repr(C)]
pub struct mpv_event_property {
    pub name: *const c_char,
    pub format: c_int,
    pub data: *mut c_void,
}
#[repr(C)]
pub struct mpv_event_log_message {
    pub prefix: *const c_char,
    pub level: *const c_char,
    pub text: *const c_char,
    pub log_level: c_int,
}
#[repr(C)]
pub struct mpv_event_end_file {
    pub reason: c_int,
    pub error: c_int,
    pub playlist_entry_id: i64,
    pub playlist_insert_id: i64,
    pub playlist_insert_num_entries: c_int,
}

pub const FORMAT_STRING: c_int = 1;
pub const FORMAT_FLAG: c_int = 3;
pub const FORMAT_DOUBLE: c_int = 5;

pub const EVENT_NONE: c_int = 0;
pub const EVENT_SHUTDOWN: c_int = 1;
pub const EVENT_LOG_MESSAGE: c_int = 2;
pub const EVENT_END_FILE: c_int = 7;
pub const EVENT_FILE_LOADED: c_int = 8;
pub const EVENT_PLAYBACK_RESTART: c_int = 21;
pub const EVENT_PROPERTY_CHANGE: c_int = 22;

pub const END_FILE_REASON_ERROR: c_int = 4;

/// 交给原生画面层（player/native.m）的 mpv 渲染函数，和那边的 `CapRenderFns` 一一对应
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RenderFns {
    pub create: unsafe extern "C" fn(*mut *mut mpv_render_context, *mut mpv_handle, *mut mpv_render_param) -> c_int,
    pub set_update_callback: unsafe extern "C" fn(*mut mpv_render_context, Option<unsafe extern "C" fn(*mut c_void)>, *mut c_void),
    pub update: unsafe extern "C" fn(*mut mpv_render_context) -> u64,
    pub render: unsafe extern "C" fn(*mut mpv_render_context, *mut mpv_render_param) -> c_int,
    pub report_swap: unsafe extern "C" fn(*mut mpv_render_context),
    pub free: unsafe extern "C" fn(*mut mpv_render_context),
}

/// 加载好的 libmpv
pub struct Lib {
    pub path: PathBuf,
    client_api_version: unsafe extern "C" fn() -> std::ffi::c_ulong,
    create: unsafe extern "C" fn() -> *mut mpv_handle,
    initialize: unsafe extern "C" fn(*mut mpv_handle) -> c_int,
    terminate_destroy: unsafe extern "C" fn(*mut mpv_handle),
    set_option_string: unsafe extern "C" fn(*mut mpv_handle, *const c_char, *const c_char) -> c_int,
    command: unsafe extern "C" fn(*mut mpv_handle, *mut *const c_char) -> c_int,
    command_async: unsafe extern "C" fn(*mut mpv_handle, u64, *mut *const c_char) -> c_int,
    set_property_string: unsafe extern "C" fn(*mut mpv_handle, *const c_char, *const c_char) -> c_int,
    get_property_string: unsafe extern "C" fn(*mut mpv_handle, *const c_char) -> *mut c_char,
    free: unsafe extern "C" fn(*mut c_void),
    observe_property: unsafe extern "C" fn(*mut mpv_handle, u64, *const c_char, c_int) -> c_int,
    wait_event: unsafe extern "C" fn(*mut mpv_handle, f64) -> *mut mpv_event,
    request_log_messages: unsafe extern "C" fn(*mut mpv_handle, *const c_char) -> c_int,
    error_string: unsafe extern "C" fn(c_int) -> *const c_char,
    pub render: RenderFns,
}

/// 按名字从库里取一个函数；缺一个就整个不算加载成功
unsafe fn sym<T: Copy>(lib: *mut c_void, name: &str) -> Result<T, String> {
    let c = CString::new(name).map_err(|e| e.to_string())?;
    let p = libc::dlsym(lib, c.as_ptr());
    if p.is_null() {
        return Err(format!("libmpv 里没有 {name}"));
    }
    debug_assert_eq!(std::mem::size_of::<T>(), std::mem::size_of::<*mut c_void>());
    Ok(std::mem::transmute_copy::<*mut c_void, T>(&p))
}

impl Lib {
    /// 加载这个路径上的 libmpv。库留在进程里不卸载（mpv 起的线程、注册的回调都在里面）
    pub fn load(path: &Path) -> Result<Lib, String> {
        let c = CString::new(path.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
        // RTLD_LOCAL：它带的 ffmpeg 那些库的符号不放进全局，不和进程里别的库撞
        let h = unsafe { libc::dlopen(c.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
        if h.is_null() {
            let err = unsafe { libc::dlerror() };
            let msg = if err.is_null() { String::from("dlopen 失败") } else { unsafe { CStr::from_ptr(err) }.to_string_lossy().into_owned() };
            return Err(msg);
        }
        unsafe {
            let lib = Lib {
                path: path.to_path_buf(),
                client_api_version: sym(h, "mpv_client_api_version")?,
                create: sym(h, "mpv_create")?,
                initialize: sym(h, "mpv_initialize")?,
                terminate_destroy: sym(h, "mpv_terminate_destroy")?,
                set_option_string: sym(h, "mpv_set_option_string")?,
                command: sym(h, "mpv_command")?,
                command_async: sym(h, "mpv_command_async")?,
                set_property_string: sym(h, "mpv_set_property_string")?,
                get_property_string: sym(h, "mpv_get_property_string")?,
                free: sym(h, "mpv_free")?,
                observe_property: sym(h, "mpv_observe_property")?,
                wait_event: sym(h, "mpv_wait_event")?,
                request_log_messages: sym(h, "mpv_request_log_messages")?,
                error_string: sym(h, "mpv_error_string")?,
                render: RenderFns {
                    create: sym(h, "mpv_render_context_create")?,
                    set_update_callback: sym(h, "mpv_render_context_set_update_callback")?,
                    update: sym(h, "mpv_render_context_update")?,
                    render: sym(h, "mpv_render_context_render")?,
                    report_swap: sym(h, "mpv_render_context_report_swap")?,
                    free: sym(h, "mpv_render_context_free")?,
                },
            };
            // 客户端接口的主版本要是 2（mpv 0.35 以后）：结构的布局是照 2.x 写的
            let v = (lib.client_api_version)() as u64;
            if v >> 16 != 2 {
                return Err(format!("libmpv 的客户端接口是 {}.{}，要 2.x", v >> 16, v & 0xffff));
            }
            Ok(lib)
        }
    }

    pub fn api_version(&self) -> (u64, u64) {
        let v = unsafe { (self.client_api_version)() } as u64;
        (v >> 16, v & 0xffff)
    }
}

/// 一个 mpv 实例。mpv 的客户端接口本身可以从任何线程调
pub struct Mpv {
    pub lib: Lib,
    pub h: *mut mpv_handle,
}
unsafe impl Send for Mpv {}
unsafe impl Sync for Mpv {}

fn cs(s: &str) -> CString {
    // 路径、属性值里不会有 NUL；真有的话截到它前面
    CString::new(s.split('\0').next().unwrap_or("")).unwrap_or_default()
}

impl Mpv {
    /// 建一个还没初始化的实例（先设选项，再 `initialize`）
    pub fn create(lib: Lib) -> Result<Mpv, String> {
        let h = unsafe { (lib.create)() };
        if h.is_null() {
            return Err("mpv_create 失败".into());
        }
        Ok(Mpv { lib, h })
    }

    pub fn err(&self, code: c_int) -> String {
        unsafe { CStr::from_ptr((self.lib.error_string)(code)).to_string_lossy().into_owned() }
    }

    /// 初始化之前设选项。这个版本的 mpv 没有的选项只记一行、不算错（内置脚本的开关各版本名字不一样）
    pub fn option(&self, k: &str, v: &str) {
        let r = unsafe { (self.lib.set_option_string)(self.h, cs(k).as_ptr(), cs(v).as_ptr()) };
        if r < 0 {
            tracing::debug!("mpv 选项 {k}={v} 没设上：{}", self.err(r));
        }
    }

    pub fn initialize(&self) -> Result<(), String> {
        let r = unsafe { (self.lib.initialize)(self.h) };
        if r < 0 {
            return Err(format!("mpv_initialize：{}", self.err(r)));
        }
        Ok(())
    }

    fn args(args: &[&str]) -> (Vec<CString>, Vec<*const c_char>) {
        let owned: Vec<CString> = args.iter().map(|a| cs(a)).collect();
        let mut ptrs: Vec<*const c_char> = owned.iter().map(|a| a.as_ptr()).collect();
        ptrs.push(std::ptr::null());
        (owned, ptrs)
    }

    /// 发一条命令，等它做完
    pub fn command(&self, args: &[&str]) -> Result<(), String> {
        let (_keep, mut ptrs) = Self::args(args);
        let r = unsafe { (self.lib.command)(self.h, ptrs.as_mut_ptr()) };
        if r < 0 {
            return Err(format!("{}：{}", args.first().copied().unwrap_or(""), self.err(r)));
        }
        Ok(())
    }

    /// 发一条命令，不等（跳转、逐帧：拖进度条时一秒发几十条）
    pub fn command_async(&self, args: &[&str]) -> Result<(), String> {
        let (_keep, mut ptrs) = Self::args(args);
        let r = unsafe { (self.lib.command_async)(self.h, 0, ptrs.as_mut_ptr()) };
        if r < 0 {
            return Err(format!("{}：{}", args.first().copied().unwrap_or(""), self.err(r)));
        }
        Ok(())
    }

    pub fn set(&self, name: &str, value: &str) -> Result<(), String> {
        let r = unsafe { (self.lib.set_property_string)(self.h, cs(name).as_ptr(), cs(value).as_ptr()) };
        if r < 0 {
            return Err(format!("{name}={value}：{}", self.err(r)));
        }
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<String> {
        unsafe {
            let p = (self.lib.get_property_string)(self.h, cs(name).as_ptr());
            if p.is_null() {
                return None;
            }
            let s = CStr::from_ptr(p).to_string_lossy().into_owned();
            (self.lib.free)(p as *mut c_void);
            Some(s)
        }
    }

    pub fn get_f64(&self, name: &str) -> Option<f64> {
        self.get(name).and_then(|s| s.parse().ok())
    }

    pub fn observe(&self, id: u64, name: &str, format: c_int) {
        unsafe { (self.lib.observe_property)(self.h, id, cs(name).as_ptr(), format) };
    }

    pub fn log_level(&self, level: &str) {
        unsafe { (self.lib.request_log_messages)(self.h, cs(level).as_ptr()) };
    }

    /// 等下一个事件（最多 timeout 秒）。只能有一个线程调它
    pub fn wait_event(&self, timeout: f64) -> &mpv_event {
        unsafe { &*(self.lib.wait_event)(self.h, timeout) }
    }

    /// 销毁实例。之后这个对象不能再用
    pub fn destroy(&self) {
        unsafe { (self.lib.terminate_destroy)(self.h) };
    }
}

/// 从事件里读属性的新值
pub unsafe fn prop_value(p: &mpv_event_property) -> PropValue {
    if p.data.is_null() {
        return PropValue::None;
    }
    match p.format {
        FORMAT_STRING => PropValue::Str(CStr::from_ptr(*(p.data as *const *const c_char)).to_string_lossy().into_owned()),
        FORMAT_FLAG => PropValue::Flag(*(p.data as *const c_int) != 0),
        FORMAT_DOUBLE => PropValue::Num(*(p.data as *const f64)),
        _ => PropValue::None,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum PropValue {
    /// 这个属性现在没有值（没有文件开着时的 time-pos 之类）
    None,
    Str(String),
    Flag(bool),
    Num(f64),
}
