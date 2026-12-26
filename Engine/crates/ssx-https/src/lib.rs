use std::sync::{Arc, OnceLock};
use std::time::Duration;

use ureq::Agent;
use ureq::config::{Config, ConfigBuilder};
use ureq::tls::{Certificate, RootCerts, TlsConfig};
use ureq::typestate::AgentScope;
use ureq::unversioned::resolver::Resolver;
use ureq::unversioned::transport::DefaultConnector;

pub type Roots = Option<Arc<Vec<Certificate<'static>>>>;

pub fn install_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

pub fn system_roots() -> Arc<Vec<Certificate<'static>>> {
    static ROOTS: OnceLock<Arc<Vec<Certificate<'static>>>> = OnceLock::new();
    Arc::clone(ROOTS.get_or_init(|| {
        let found = rustls_native_certs::load_native_certs();
        Arc::new(found.certs.iter().map(|c| Certificate::from_der(c.as_ref()).to_owned()).collect())
    }))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limits {
    pub request: Duration,
    pub connect: Duration,
    pub max_head: usize,
    pub user_agent: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferLimits {
    pub connect: Duration,
    pub idle: Duration,
    pub max_head: usize,
    pub user_agent: String,
}

pub fn config(limits: &Limits, roots: &Roots) -> Config {
    builder(limits.connect, limits.max_head, &limits.user_agent, roots).timeout_global(Some(limits.request)).build()
}

pub fn transfer_config(limits: &TransferLimits, roots: &Roots) -> Config {
    builder(limits.connect, limits.max_head, &limits.user_agent, roots)
        .timeout_per_read(Some(limits.idle))
        .timeout_per_write(Some(limits.idle))
        .build()
}

fn builder(connect: Duration, max_head: usize, user_agent: &str, roots: &Roots) -> ConfigBuilder<AgentScope> {
    install_provider();
    let roots = roots.clone().unwrap_or_else(system_roots);
    let tls = TlsConfig::builder().root_certs(RootCerts::Specific(roots)).build();
    Agent::config_builder()
        .timeout_connect(Some(connect))
        .max_response_header_size(max_head)
        .http_status_as_error(false)
        .max_redirects(0)
        .proxy(None)
        .user_agent(user_agent)
        .tls_config(tls)
}

pub fn agent(limits: &Limits, roots: &Roots) -> Agent {
    config(limits, roots).into()
}

pub fn agent_with(limits: &Limits, roots: &Roots, resolver: impl Resolver) -> Agent {
    Agent::with_parts(config(limits, roots), DefaultConnector::new(), resolver)
}

pub fn transfer_agent_with(limits: &TransferLimits, roots: &Roots, resolver: impl Resolver) -> Agent {
    Agent::with_parts(transfer_config(limits, roots), DefaultConnector::new(), resolver)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limits() -> Limits {
        Limits {
            request: Duration::from_secs(8),
            connect: Duration::from_secs(5),
            max_head: 16 * 1024,
            user_agent: "test-agent/1".into(),
        }
    }

    #[test]
    fn an_agent_has_the_callers_limits_and_follows_nothing() {
        let config = config(&limits(), &Some(Arc::new(Vec::new())));
        let t = config.timeouts();
        assert_eq!((t.global, t.connect), (Some(Duration::from_secs(8)), Some(Duration::from_secs(5))));
        assert_eq!(config.max_response_header_size(), 16 * 1024);
        assert_eq!((config.max_redirects(), config.http_status_as_error()), (0, false));
        assert!(config.proxy().is_none());
        assert_eq!(
            format!("{:?}", config.user_agent()),
            format!("{:?}", ureq::config::AutoHeaderValue::from("test-agent/1"))
        );
        assert!(matches!(config.tls_config().root_certs(), RootCerts::Specific(r) if r.is_empty()));
        assert!(rustls::crypto::CryptoProvider::get_default().is_some(), "the provider is installed");
    }

    #[test]
    fn a_transfers_agent_bounds_each_read_and_write_and_not_the_whole_request() {
        let limits = TransferLimits {
            connect: Duration::from_secs(30),
            idle: Duration::from_secs(30),
            max_head: 8 * 1024,
            user_agent: "test-agent/1".into(),
        };
        let config = transfer_config(&limits, &Some(Arc::new(Vec::new())));
        let t = config.timeouts();
        assert_eq!((t.global, t.per_call, t.connect), (None, None, Some(Duration::from_secs(30))));
        assert_eq!((t.send_body, t.recv_response, t.recv_body), (None, None, None));
        let idle = Some(Duration::from_secs(30));
        assert_eq!((config.timeout_per_read(), config.timeout_per_write()), (idle, idle));
        assert_eq!((config.max_redirects(), config.http_status_as_error()), (0, false));
        assert!(config.proxy().is_none());
        assert_eq!(config.max_response_header_size(), 8 * 1024);
    }

    #[test]
    fn the_system_roots_are_read_once_and_used_without_roots_of_a_test() {
        assert!(Arc::ptr_eq(&system_roots(), &system_roots()));
        let config = config(&limits(), &None);
        assert!(matches!(config.tls_config().root_certs(), RootCerts::Specific(r) if Arc::ptr_eq(r, &system_roots())));
    }
}
