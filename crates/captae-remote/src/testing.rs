//! 只给测试用（特性 `test-roots`）：在本机起一个 https 的服务，证书由一张现造的测试根证书签；
//! 同一个进程里连服务器的客户端（`Client::for_server`、`pair_server`）另外信这张根证书。
//! 用来在电脑上测「手机连自己部署的服务器」这条路：真的走 TLS、真的校验证书链和主机名，只是根证书是测试的。

use crate::server::TestListener;
use axum::extract::connect_info::{ConnectInfo, Connected};
use axum::extract::Request;
use axum::middleware::Next;
use axum::serve::IncomingStream;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use std::net::SocketAddr;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

/// 起好的测试服务。丢掉它（或者 `cancel`）就停
pub struct TestHttps {
    /// `https://localhost:<端口>`
    pub origin: String,
    pub cancel: CancellationToken,
}

impl Drop for TestHttps {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

/// 连接的对端地址
#[derive(Clone, Copy)]
struct Peer(SocketAddr);

impl Connected<IncomingStream<'_, TestListener>> for Peer {
    fn connect_info(stream: IncomingStream<'_, TestListener>) -> Self {
        Peer(*stream.remote_addr())
    }
}

/// 造一张测试根证书和它签给 `names` 的证书：`(根证书 DER, 证书 DER, 私钥 DER)`
pub fn make_chain(names: &[&str]) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    use rcgen::{BasicConstraints, CertificateParams, DnType, IsCa, Issuer, KeyPair, KeyUsagePurpose};
    let ca_key = KeyPair::generate().expect("生成根证书的密钥");
    let mut ca = CertificateParams::new(Vec::<String>::new()).expect("根证书的参数");
    ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    ca.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    ca.distinguished_name.push(DnType::CommonName, "Captae Test Root");
    let ca_cert = ca.self_signed(&ca_key).expect("签根证书");
    let issuer = Issuer::new(ca, ca_key);
    let key = KeyPair::generate().expect("生成证书的密钥");
    let leaf = CertificateParams::new(names.iter().map(|n| n.to_string()).collect::<Vec<_>>()).expect("证书的参数");
    let cert = leaf.signed_by(&key, &issuer).expect("签证书");
    (ca_cert.der().to_vec(), cert.der().to_vec(), key.serialize_der())
}

/// 在 `127.0.0.1` 的随机端口上起 `app`，地址是 `https://localhost:<端口>`，并让这个进程里连服务器的客户端信它的根证书。
/// 请求里带着连接的对端地址（`ConnectInfo<SocketAddr>`），和正式的服务器程序一样
pub async fn https(app: axum::Router) -> TestHttps {
    https_with(app, true).await
}

/// 同 [`https`]，`trusted` 为 false 时不把根证书交给客户端：用来测「证书这台手机不认」
pub async fn https_with(app: axum::Router, trusted: bool) -> TestHttps {
    let (root, cert, key) = make_chain(&["localhost"]);
    if trusted {
        crate::client::trust_test_root(&root);
    }
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut cfg = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("TLS 版本")
        .with_no_client_auth()
        .with_single_cert(vec![CertificateDer::from(cert)], PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key)))
        .expect("证书和私钥");
    cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
    let tcp = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.expect("绑端口");
    let port = tcp.local_addr().expect("端口").port();
    let cancel = CancellationToken::new();
    let listener = crate::server::test_listener(tcp, Arc::new(cfg), cancel.clone());
    let c = cancel.clone();
    // 对端地址：axum 只给它自己的 TcpListener 配了 `ConnectInfo<SocketAddr>`，这里的监听是自己的类型，转一道
    let app = app.layer(axum::middleware::from_fn(|ConnectInfo(p): ConnectInfo<Peer>, mut req: Request, next: Next| async move {
        req.extensions_mut().insert(ConnectInfo(p.0));
        next.run(req).await
    }));
    tokio::spawn(async move {
        let _ = axum::serve(listener, app.into_make_service_with_connect_info::<Peer>()).with_graceful_shutdown(async move { c.cancelled().await }).await;
    });
    TestHttps { origin: format!("https://localhost:{port}"), cancel }
}
