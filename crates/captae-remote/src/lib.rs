//! Captae 远程控制：手机在同一个 Wi-Fi 下遥控电脑上的 Captae。
//!
//! - `server`（默认开）：桌面端的局域网 HTTPS 服务、配对、白名单接口、实时事件、Bonjour 广播。见 [`server`]。
//! - `host`：只有白名单接口和实时事件，寄在自己部署的服务器程序里（`Remote::hosted`）：手机在哪都连得上，认人和 https 由那个程序管。
//! - `client`（默认开）：手机端的客户端。连电脑按证书指纹钉死；连自己部署的服务器用系统的证书校验。见 [`client`] 和 CLIENT.md。
//! - `discover`：用 Rust 做 Bonjour 发现（iOS 不开，用系统的 NWBrowser）。
//!
//! 设计见 work/mobile/PLAN.md 5.3，结果和实测记录见 work/mobile/M2.md。

pub mod proto;

#[cfg(feature = "host")]
pub mod server;

#[cfg(feature = "client")]
pub mod client;

#[cfg(feature = "discover")]
pub mod discover;

#[cfg(feature = "test-roots")]
pub mod testing;
