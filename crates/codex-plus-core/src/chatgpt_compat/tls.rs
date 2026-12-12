//! ChatGPT 兼容服务的回环证书，沿用既有的证书存储格式。

use std::path::Path;
use std::sync::Arc;

use anyhow::Context;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const VALID_DAYS: i64 = 800;
const RENEW_BEFORE_DAYS: i64 = 30;
const MAX_SANS: usize = 24;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredCertificate {
    pub cert_pem: String,
    pub key_pem: String,
    pub names: Vec<String>,
    /// Unix 秒。
    pub not_after: i64,
}

impl StoredCertificate {
    /// 证书 DER 的 SHA-256，冒号分隔的大写十六进制（与浏览器证书详情里的写法一致）。
    pub fn fingerprint(&self) -> String {
        let der = pem_to_der(&self.cert_pem).unwrap_or_default();
        Sha256::digest(&der)
            .iter()
            .map(|byte| format!("{byte:02X}"))
            .collect::<Vec<_>>()
            .join(":")
    }

    fn covers(&self, names: &[String]) -> bool {
        names.iter().all(|name| self.names.contains(name))
    }
}

fn pem_to_der(pem: &str) -> Option<Vec<u8>> {
    use base64::Engine;
    let body: String = pem
        .lines()
        .filter(|line| !line.starts_with("-----"))
        .collect();
    base64::engine::general_purpose::STANDARD
        .decode(body.trim())
        .ok()
}

pub fn generate(names: &[String], now: time::OffsetDateTime) -> anyhow::Result<StoredCertificate> {
    let mut params = rcgen::CertificateParams::new(names.to_vec()).context("证书地址无效")?;
    params
        .distinguished_name
        .push(rcgen::DnType::CommonName, "Codex++");
    params.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];
    params.not_before = now - time::Duration::days(1);
    params.not_after = now + time::Duration::days(VALID_DAYS);
    let key = rcgen::KeyPair::generate().context("生成证书密钥失败")?;
    let cert = params.self_signed(&key).context("签发证书失败")?;
    Ok(StoredCertificate {
        cert_pem: cert.pem(),
        key_pem: key.serialize_pem(),
        names: names.to_vec(),
        not_after: params.not_after.unix_timestamp(),
    })
}

pub fn load_from(path: &Path) -> Option<StoredCertificate> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// 读出现有证书；没有、快到期、或没覆盖当前地址时重签（保留旧地址）。
pub fn ensure_certificate_at(path: &Path) -> anyhow::Result<StoredCertificate> {
    let wanted = vec!["localhost".to_owned(), "127.0.0.1".to_owned()];
    let now = time::OffsetDateTime::now_utc();
    let existing = load_from(path);
    if let Some(existing) = &existing {
        let fresh = existing.not_after - now.unix_timestamp() > RENEW_BEFORE_DAYS * 86_400;
        if fresh && existing.covers(&wanted) {
            return Ok(existing.clone());
        }
    }
    let mut names = wanted;
    if let Some(existing) = existing {
        for name in existing.names {
            if !names.contains(&name) && names.len() < MAX_SANS {
                names.push(name);
            }
        }
    }
    let certificate = generate(&names, now)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    crate::settings::atomic_write(path, &serde_json::to_vec_pretty(&certificate)?)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(certificate)
}

pub fn server_config(certificate: &StoredCertificate) -> anyhow::Result<Arc<rustls::ServerConfig>> {
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
    let cert = CertificateDer::from(pem_to_der(&certificate.cert_pem).context("证书内容无效")?);
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(
        pem_to_der(&certificate.key_pem).context("证书密钥无效")?,
    ));
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .context("TLS 协议版本配置失败")?
    .with_no_client_auth()
    .with_single_cert(vec![cert], key)
    .context("TLS 证书配置失败")?;
    Ok(Arc::new(config))
}
