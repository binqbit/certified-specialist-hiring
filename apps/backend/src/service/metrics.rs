use anyhow::Result;
use prometheus::{HistogramOpts, HistogramVec, IntGauge, IntGaugeVec, Opts, Registry, TextEncoder};

use crate::Role;

pub struct Metrics {
    registry: Registry,
    ready: IntGauge,
    pub dependency: IntGaugeVec,
    pub request_duration: HistogramVec,
    pub last_heartbeat: Option<IntGauge>,
}

impl Metrics {
    pub fn new(role: Role) -> Result<Self> {
        let registry = Registry::new();
        let ready = IntGauge::new(
            "csh_backend_ready",
            "Whether this process has a recent successful dependency check.",
        )?;
        registry.register(Box::new(ready.clone()))?;
        let dependency = IntGaugeVec::new(
            Opts::new(
                "csh_backend_dependency_ready",
                "Availability of each configured dependency.",
            ),
            &["dependency"],
        )?;
        registry.register(Box::new(dependency.clone()))?;
        let request_duration = HistogramVec::new(
            HistogramOpts::new(
                "csh_backend_http_request_duration_seconds",
                "HTTP request duration by response status code.",
            ),
            &["status"],
        )?;
        registry.register(Box::new(request_duration.clone()))?;
        let last_heartbeat = if role == Role::Worker {
            let gauge = IntGauge::new(
                "csh_worker_heartbeat_last_success_timestamp_seconds",
                "Unix timestamp of the last database heartbeat committed by this process.",
            )?;
            registry.register(Box::new(gauge.clone()))?;
            Some(gauge)
        } else {
            None
        };
        Ok(Self {
            registry,
            dependency,
            ready,
            request_duration,
            last_heartbeat,
        })
    }

    pub fn render(&self, ready: bool) -> Result<String> {
        self.ready.set(i64::from(ready));
        Ok(TextEncoder::new().encode_to_string(&self.registry.gather())?)
    }
}
