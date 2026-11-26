use anyhow::{ensure, Context, Result};
use aws_credential_types::Credentials;
use aws_sigv4::{
    http_request::{sign, PayloadChecksumKind, SignableBody, SignableRequest, SigningSettings},
    sign::v4,
};
use axum::body::Bytes;
use reqwest::{Client, Method, StatusCode};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    time::{Duration, SystemTime},
};
use tokio::sync::OnceCell;
use url::Url;

pub(super) const MAX_BYTES: usize = 16 * 1024 * 1024;
#[cfg_attr(test, derive(Clone))]
pub(super) struct Store {
    client: Client,
    endpoint: Url,
    bucket: String,
    region: String,
    credentials: Credentials,
}
static STORE: OnceCell<Store> = OnceCell::const_new();

pub(super) fn secret(name: &str) -> Result<String> {
    let contents = fs::read_to_string(env::var(name).with_context(|| format!("missing {name}"))?)?;
    let value = contents.trim();
    ensure!(!value.is_empty(), "empty credential file");
    Ok(value.to_owned())
}
pub(super) async fn configured() -> Result<&'static Store> {
    STORE
        .get_or_try_init(|| async {
            let endpoint = Url::parse(&env::var("CSH_S3_ENDPOINT")?)?;
            let host = endpoint.host_str().context("missing S3 host")?;
            ensure!(
                endpoint.scheme() == "https"
                    || (endpoint.scheme() == "http"
                        && (matches!(host, "localhost" | "objects")
                            || host
                                .trim_matches(['[', ']'])
                                .parse::<std::net::IpAddr>()
                                .is_ok_and(|ip| ip.is_loopback()))),
                "invalid S3 origin"
            );
            ensure!(
                endpoint.username().is_empty()
                    && endpoint.password().is_none()
                    && endpoint.query().is_none()
                    && endpoint.fragment().is_none()
                    && endpoint.path() == "/",
                "expected S3 origin"
            );
            let bucket = env::var("CSH_S3_BUCKET")?;
            ensure!(
                !bucket.is_empty()
                    && bucket.bytes().all(|c| c.is_ascii_lowercase()
                        || c.is_ascii_digit()
                        || c == b'-'
                        || c == b'.')
                    && !bucket.contains("..")
                    && bucket != ".",
                "invalid S3 bucket"
            );
            Ok(Store {
                client: Client::builder()
                    .connect_timeout(Duration::from_secs(4))
                    .timeout(Duration::from_secs(25))
                    .redirect(reqwest::redirect::Policy::none())
                    .build()?,
                endpoint,
                bucket,
                region: env::var("CSH_S3_REGION").unwrap_or_else(|_| "us-east-1".into()),
                credentials: Credentials::new(
                    secret("CSH_S3_ACCESS_KEY_FILE")?,
                    secret("CSH_S3_SECRET_KEY_FILE")?,
                    None,
                    None,
                    "delivery",
                ),
            })
        })
        .await
}

/// Exercise API writes and signer reads with their own S3 credentials in a single test process.
#[cfg(test)]
pub(super) async fn rehearsal_writer() -> Result<Store> {
    let signer = configured().await?;
    let credentials = Credentials::new(
        secret("CSH_REHEARSAL_S3_WRITER_ID_FILE")?,
        secret("CSH_REHEARSAL_S3_WRITER_SECRET_FILE")?,
        None,
        None,
        "rehearsal-api",
    );
    Ok(Store {
        credentials,
        ..signer.clone()
    })
}

pub(super) fn object_key(
    deployment: &str,
    proposal: &str,
    agreement: &str,
    digest: &str,
) -> String {
    let namespace = Sha256::digest(format!("{deployment}/{proposal}").as_bytes());
    format!("work/{}/{agreement}/{digest}", hex::encode(namespace))
}

impl Store {
    async fn request(&self, method: Method, key: &str, body: Bytes) -> Result<reqwest::Response> {
        let mut url = self.endpoint.clone();
        url.set_path(&format!("/{}/{key}", self.bucket));
        let conditional = (method == Method::PUT).then_some(("if-none-match", "*"));
        let identity = self.credentials.clone().into();
        let mut settings = SigningSettings::default();
        settings.payload_checksum_kind = PayloadChecksumKind::XAmzSha256;
        let params = v4::SigningParams::builder()
            .identity(&identity)
            .region(&self.region)
            .name("s3")
            .time(SystemTime::now())
            .settings(settings)
            .build()?
            .into();
        let signable = SignableRequest::new(
            method.as_str(),
            url.as_str(),
            conditional.into_iter(),
            SignableBody::Bytes(&body),
        )?;
        let (instructions, _) = sign(signable, &params)?.into_parts();
        let mut request = self.client.request(method, url);
        if let Some((name, value)) = conditional {
            request = request.header(name, value);
        }
        for (name, value) in instructions.headers() {
            request = request.header(name, value);
        }
        Ok(request.body(body).send().await?)
    }

    /// The health object is immutable and contains no participant data.
    /// Both roles must be able to read the bytes; the API also needs conditional write access.
    pub(super) async fn check_access(&self, writer: bool) -> Result<()> {
        const KEY: &str = "work/_readiness/v1";
        const BODY: &[u8] = b"Certified delivery storage v1";
        let digest = hex::encode(Sha256::digest(BODY));
        if writer {
            let response = self
                .request(Method::PUT, KEY, Bytes::from_static(BODY))
                .await?;
            ensure!(
                response.status().is_success()
                    || response.status() == StatusCode::PRECONDITION_FAILED,
                "conditional object write unavailable"
            );
        }
        self.get(KEY, &digest).await?;
        Ok(())
    }

    pub(super) async fn put(&self, key: &str, content: Bytes, digest: &str) -> Result<()> {
        let response = self.request(Method::PUT, key, content).await?;
        if response.status() == StatusCode::PRECONDITION_FAILED {
            self.get(key, digest).await?;
        } else {
            ensure!(
                response.status().is_success(),
                "object storage refused write ({})",
                response.status()
            );
        }
        Ok(())
    }

    pub(super) async fn get(&self, key: &str, digest: &str) -> Result<Vec<u8>> {
        let mut response = self.request(Method::GET, key, Bytes::new()).await?;
        ensure!(
            response.status() == StatusCode::OK,
            "object storage refused read ({})",
            response.status()
        );
        let mut data = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            ensure!(
                data.len() + chunk.len() <= MAX_BYTES,
                "stored material is too large"
            );
            data.extend_from_slice(&chunk);
        }
        ensure!(
            hex::encode(Sha256::digest(&data)) == digest,
            "stored material digest differs"
        );
        Ok(data)
    }
}
