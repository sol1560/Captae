//! Android 上系统的证书校验说「已吊销」时再查一遍，分清「真的吊销了」和「吊销列表下不到」。
//!
//! `rustls-platform-verifier` 在 Android 上先问 OCSP、不行再下吊销列表（CRL）。Let's Encrypt、Google Trust Services 这些
//! 2025 年起不再给 OCSP 地址，只有 CRL；这时 CRL 一下不到（被墙、代理只在 App 里设了、明文 http 被拦），Android 抛的是
//! 「证书没写 OCSP 地址」，库把它也算成「已吊销」，好好的网站就连不上了
//! （<https://github.com/rustls/rustls-platform-verifier/issues/221>，0.7.1 只放开了 CRL 地址的明文）。
//! 这里只在它说「已吊销」时插一手，别的错原样返回：让 Kotlin 那头（`CaptaeTls.notRevoked`）只按 CRL 再查一次，
//! 列表里真有这张证书照样拒绝，列表下不到就放行（和库自己想要的「软失败」一样）。

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{CertificateError, DigitallySignedStruct, Error, SignatureScheme};
use std::sync::Arc;

/// 这条证书链（DER，第一张是服务器的）、这个主机名：证书链可信、并且没查到被吊销才返回 true
pub type NotRevoked = fn(&[&[u8]], &str) -> bool;

pub struct Recheck {
    pub inner: Arc<dyn ServerCertVerifier>,
    pub not_revoked: NotRevoked,
}

impl std::fmt::Debug for Recheck {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Recheck").field("inner", &self.inner).finish_non_exhaustive()
    }
}

impl ServerCertVerifier for Recheck {
    fn verify_server_cert(&self, end: &CertificateDer<'_>, mid: &[CertificateDer<'_>], name: &ServerName<'_>, ocsp: &[u8], now: UnixTime) -> Result<ServerCertVerified, Error> {
        match self.inner.verify_server_cert(end, mid, name, ocsp, now) {
            // 服务器自己带了 OCSP 结果的不插手：那份结果说吊销了就是吊销了
            Err(Error::InvalidCertificate(CertificateError::Revoked)) if ocsp.is_empty() => {}
            other => return other,
        }
        let chain: Vec<&[u8]> = std::iter::once(end).chain(mid).map(|c| c.as_ref()).collect();
        let host = name.to_str();
        if !(self.not_revoked)(&chain, host.strip_suffix('.').unwrap_or(&host)) {
            return Err(Error::InvalidCertificate(CertificateError::Revoked));
        }
        // 库查完吊销才核对主机名，走到这里还没核对过
        rustls::client::verify_server_name(&rustls::server::ParsedCertificate::try_from(end)?, name)?;
        tracing::info!("{host} 的吊销列表下不到，按没吊销算");
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> {
        self.inner.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> {
        self.inner.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.inner.supported_verify_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 假的系统校验：固定回一个结果
    #[derive(Debug)]
    struct Fixed(Option<CertificateError>);

    impl ServerCertVerifier for Fixed {
        fn verify_server_cert(&self, _: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: &ServerName<'_>, _: &[u8], _: UnixTime) -> Result<ServerCertVerified, Error> {
            match &self.0 {
                None => Ok(ServerCertVerified::assertion()),
                Some(e) => Err(Error::InvalidCertificate(e.clone())),
            }
        }
        fn verify_tls12_signature(&self, _: &[u8], _: &CertificateDer<'_>, _: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> {
            unreachable!()
        }
        fn verify_tls13_signature(&self, _: &[u8], _: &CertificateDer<'_>, _: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> {
            unreachable!()
        }
        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            vec![]
        }
    }

    fn run(system: Option<CertificateError>, not_revoked: NotRevoked, host: &str, ocsp: &[u8]) -> Result<(), CertificateError> {
        let cert = rcgen::generate_simple_self_signed(vec!["good.test".to_string()]).unwrap().cert.der().clone();
        let v = Recheck { inner: Arc::new(Fixed(system)), not_revoked };
        match v.verify_server_cert(&cert, &[], &ServerName::try_from(host).unwrap(), ocsp, UnixTime::now()) {
            Ok(_) => Ok(()),
            Err(Error::InvalidCertificate(e)) => Err(e),
            Err(e) => panic!("{e}"),
        }
    }

    #[test]
    fn only_a_false_revoked_is_let_through() {
        let never: NotRevoked = |_, _| panic!("不该再问");
        // 系统认、系统因为别的不认：原样，不再问
        assert_eq!(run(None, never, "good.test", b""), Ok(()));
        assert_eq!(run(Some(CertificateError::UnknownIssuer), never, "good.test", b""), Err(CertificateError::UnknownIssuer));
        // 服务器带来的 OCSP 结果说吊销了：不再问
        assert_eq!(run(Some(CertificateError::Revoked), never, "good.test", b"x"), Err(CertificateError::Revoked));
        // 吊销列表下不到：放行；真吊销：照样拒绝
        assert_eq!(run(Some(CertificateError::Revoked), |c, h| c.len() == 1 && h == "good.test", "good.test", b""), Ok(()));
        assert_eq!(run(Some(CertificateError::Revoked), |_, _| false, "good.test", b""), Err(CertificateError::Revoked));
        // 放行之前主机名还要对得上
        assert!(run(Some(CertificateError::Revoked), |_, _| true, "evil.test", b"").is_err());
    }
}
