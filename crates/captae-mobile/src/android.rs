//! Android 上的 JNI 入口：初始化系统证书校验（rustls-platform-verifier 要拿到 App 的 Context 才能调 Android 的证书库）。
//!
//! Kotlin 那边（`kotlin/CaptaeTls.kt`，构建脚本复制到绑定旁边）在建 `MobileCore` 之前调一次：
//! ```kotlin
//! CaptaeTls.init(applicationContext)
//! ```
//! 没调的话核心库退回编进程序的 Mozilla 根证书（webpki-roots），不会崩。
//! 另外 App 要带上 rustls-platform-verifier 的 Kotlin 部分（Maven 包 `rustls:rustls-platform-verifier`），见 work/mobile/M1.md。
//!
//! **连自己部署的服务器时多一道**（`app_trusts`）：rustls-platform-verifier 在 Android 上拿「系统证书 + 用户装的证书」直接校验，
//! 不看 App 的网络安全配置，正式版也会认用户装的根证书。所以连服务器时系统的校验过了以后，再回头问 Kotlin 的
//! `CaptaeTls.appTrusts(证书链, 主机名)`：它用 Android 默认的那个信任管理器，那个是照 App 的网络安全配置来的
//! （正式版只认系统自带的根证书；debug 包的配置另外认用户装的，测试时用自己造的根证书）。
//! 下载（核心库的 `net.rs`）不过这一道，照旧跟着系统走（公司代理的根证书那种情况）。
//!
//! **系统说「已吊销」时再查一遍**（`not_revoked`，下载和连服务器都过）：为什么见 `revoked.rs`。

use jni::errors::LogErrorAndDefault;
use jni::objects::{Global, JByteArray, JClass, JObject, JObjectArray, JValue};
use jni::sys::jboolean;
use jni::{jni_sig, jni_str, EnvUnowned, JavaVM};
use std::sync::{Arc, OnceLock};

/// 回头调 Kotlin 要用的两样：虚拟机，和 `CaptaeTls` 这个类（初始化时在 Java 的线程上拿到的；
/// Rust 自己的线程上按名字找不到 App 的类）
struct Jvm {
    vm: JavaVM,
    class: Global<JClass<'static>>,
}

static JVM: OnceLock<Jvm> = OnceLock::new();

/// `app.captae.core.CaptaeTls.init(context)`：成功返回 true。失败只记日志、返回 false（不抛 Java 异常），核心库退回编进程序的根证书
#[no_mangle]
pub extern "system" fn Java_app_captae_core_CaptaeTls_init<'local>(mut env: EnvUnowned<'local>, class: JClass<'local>, context: JObject<'local>) -> jboolean {
    let ok = env
        .with_env(|env| -> Result<bool, jni::errors::Error> {
            // 先把「再问一遍」接好，再让系统的校验可用：两样要么都有，要么都没有（都没有时连服务器用编进程序的根证书，那份里没有用户装的）
            if JVM.get().is_none() {
                let (vm, class) = (env.get_java_vm()?, env.new_global_ref(&class)?);
                if JVM.set(Jvm { vm, class }).is_ok() {
                    captae_remote::client::set_server_trust_check(Arc::new(app_trusts));
                    captae_remote::client::set_wrap_verifier(recheck_revoked);
                    captae_core::net::set_wrap_verifier(recheck_revoked);
                }
            }
            match rustls_platform_verifier::android::init_with_env(env, context) {
                Ok(()) => {
                    captae_core::net::set_platform_tls_ready();
                    Ok(true)
                }
                Err(e) => {
                    tracing::warn!("系统证书校验初始化失败，退回编进程序的根证书：{e}");
                    Ok(false)
                }
            }
        })
        .resolve::<LogErrorAndDefault>();
    ok
}

fn recheck_revoked(inner: Arc<dyn rustls::client::danger::ServerCertVerifier>) -> Arc<dyn rustls::client::danger::ServerCertVerifier> {
    Arc::new(crate::revoked::Recheck { inner, not_revoked })
}

/// App 自己的网络安全配置认不认这条证书链（DER，第一张是服务器的）
fn app_trusts(chain: &[&[u8]], host: &str) -> bool {
    ask(jni_str!("appTrusts"), chain, host)
}

/// 只按吊销列表再查一次：没查到被吊销（含列表下不到）返回 true
fn not_revoked(chain: &[&[u8]], host: &str) -> bool {
    ask(jni_str!("notRevoked"), chain, host)
}

/// 调 `CaptaeTls` 上的一个方法（证书链，主机名）→ 是不是。问不成（调不到 Kotlin、那边抛了异常）一律算不是
fn ask(method: &'static jni::strings::JNIStr, chain: &[&[u8]], host: &str) -> bool {
    let Some(j) = JVM.get() else { return false };
    // 用完就把线程从虚拟机上摘下来（rustls-platform-verifier 自己也是这么做的），不把 tokio 的线程一直挂在上面
    let r = j.vm.attach_current_thread_for_scope(|env| -> Result<bool, jni::errors::Error> {
        let certs = JObjectArray::<JByteArray>::new(env, chain.len(), &JByteArray::null())?;
        for (i, der) in chain.iter().enumerate() {
            let one = env.byte_array_from_slice(der)?;
            certs.set_element(env, i, one)?;
        }
        let host = env.new_string(host)?;
        env.call_static_method(&j.class, method, jni_sig!((byte[][], JString) -> jboolean), &[JValue::from(&JObject::from(certs)), JValue::from(&host)])?.z()
    });
    match r {
        Ok(yes) => yes,
        Err(e) => {
            tracing::warn!("问不到 Kotlin 那头这张证书行不行（{method}），按不行算：{e}");
            false
        }
    }
}
