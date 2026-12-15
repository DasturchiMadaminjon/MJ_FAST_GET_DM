//! Probe: server faylni qanday berishini aniqlash.
//!
//! `GET` + `Range: bytes=0-0` yuboriladi:
//! - `206` → Range qo'llab-quvvatlanadi, hajm `Content-Range` dan olinadi
//! - `200` → Range yo'q, hajm `Content-Length` dan (bo'lsa)

use reqwest::header::{
    CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_RANGE, ETAG, LAST_MODIFIED, RANGE,
};
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};

use crate::config::RequestContext;
use crate::error::{EngineError, Result};
use crate::filename;

/// Probe natijasi.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProbeInfo {
    /// Redirectlardan keyingi yakuniy manzil.
    pub final_url: String,
    /// Fayl hajmi (noma'lum bo'lishi mumkin).
    pub size: Option<u64>,
    /// Server `Range` so'rovlarini qo'llaydimi.
    pub accept_ranges: bool,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    /// Xavfsiz holga keltirilgan fayl nomi.
    pub file_name: String,
}

/// `bytes 0-0/12345` → `Some(12345)`. `*` bo'lsa → `None`.
pub fn parse_content_range_total(value: &str) -> Option<u64> {
    let total = value.trim().rsplit('/').next()?;
    total.trim().parse().ok()
}

/// URL faqat http/https ekanini tekshiradi.
pub fn validate_url(url: &str) -> Result<reqwest::Url> {
    let parsed =
        reqwest::Url::parse(url.trim()).map_err(|e| EngineError::InvalidUrl(e.to_string()))?;
    match parsed.scheme() {
        "http" | "https" => Ok(parsed),
        s => Err(EngineError::InvalidUrl(format!(
            "qo'llab-quvvatlanmaydigan sxema: {s}"
        ))),
    }
}

/// Serverga probe so'rovi yuboradi.
pub async fn probe(
    client: &reqwest::Client,
    url: &str,
    ctx: &RequestContext,
    user_agent: &str,
) -> Result<ProbeInfo> {
    let parsed = validate_url(url)?;
    let req = ctx.apply(client.get(parsed).header(RANGE, "bytes=0-0"), user_agent);
    let resp = req.send().await?;
    let status = resp.status();
    let headers = resp.headers().clone();
    let final_url = resp.url().to_string();
    drop(resp); // tanani o'qimaymiz

    let header_str = |name| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
    };

    let (size, accept_ranges) = match status {
        StatusCode::PARTIAL_CONTENT => {
            let total = header_str(CONTENT_RANGE)
                .as_deref()
                .and_then(parse_content_range_total);
            (total, total.is_some())
        }
        s if s.is_success() => {
            let len = header_str(CONTENT_LENGTH).and_then(|v| v.parse().ok());
            (len, false)
        }
        s => return Err(EngineError::BadStatus(s.as_u16())),
    };

    let raw_name = header_str(CONTENT_DISPOSITION)
        .as_deref()
        .and_then(filename::from_content_disposition)
        .or_else(|| filename::from_url(&final_url))
        .unwrap_or_else(|| filename::FALLBACK_NAME.to_string());

    Ok(ProbeInfo {
        final_url,
        size,
        accept_ranges,
        etag: header_str(ETAG),
        last_modified: header_str(LAST_MODIFIED),
        file_name: filename::sanitize(&raw_name),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_content_range_total() {
        assert_eq!(parse_content_range_total("bytes 0-0/12345"), Some(12345));
        assert_eq!(parse_content_range_total("bytes 0-0/*"), None);
    }

    #[test]
    fn validate_url_rejects_non_http_schemes() {
        assert!(validate_url("https://example.com/a").is_ok());
        assert!(validate_url("file:///etc/passwd").is_err());
        assert!(validate_url("javascript:alert(1)").is_err());
        assert!(validate_url("not a url").is_err());
    }
}
