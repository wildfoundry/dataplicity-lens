use crate::{
    backoff::{Gate, INTERVAL_HEADER, Outcome, startup_delay},
    buffer::{Ring, encode_batch},
    ipc, wait, wall_ms,
};
use anyhow::{Context, Result, bail};
use rustix::fs::OFlags;
use serde::{Deserialize, Serialize};
use std::{
    fmt,
    fs::{self, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, atomic::Ordering},
    time::{Duration, Instant},
};

#[derive(Serialize, Deserialize)]
struct State {
    server_url: String,
    registration_id: String,
    device_hash: Option<String>,
    device_secret: Option<String>,
    #[serde(default)]
    syslog_upload: bool,
    #[serde(default)]
    syslog_reason: String,
    #[serde(default)]
    syslog_token: Option<String>,
    gate: Gate,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    registration_gate: Option<Gate>,
}

impl State {
    fn registration_gate(&mut self) -> &mut Gate {
        // Older state shared one gate. Preserve its deadline until the
        // publisher has observed that it is safe to send another request.
        self.registration_gate.get_or_insert_with(|| Gate {
            failures: self.gate.failures,
            not_before_ms: self.gate.not_before_ms,
            halted: self.gate.halted,
            ..Gate::default()
        })
    }

    fn reserve_upload(&mut self, now: u64) {
        // The upload loop calls this only after the existing gate is ready.
        // Future report deadlines should not delay an explicit registration.
        self.registration_gate.get_or_insert_with(Gate::default);
        self.gate.reserve_attempt(now);
    }
}
impl fmt::Debug for State {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("State")
            .field("credentials", &"[redacted]")
            .field("gate", &self.gate)
            .finish()
    }
}
fn private_dir(path: &Path) -> Result<()> {
    let meta = path.symlink_metadata()?;
    if !meta.is_dir()
        || meta.uid() != rustix::process::geteuid().as_raw()
        || meta.mode() & 0o077 != 0
    {
        bail!("publisher state directory must be owned by this account with mode 0700");
    }
    Ok(())
}
fn read_state(dir: &Path) -> Result<State> {
    private_dir(dir)?;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(OFlags::NOFOLLOW.bits() as i32)
        .open(dir.join("state.json"))?;
    let meta = file.metadata()?;
    if !meta.is_file()
        || meta.uid() != rustix::process::geteuid().as_raw()
        || meta.mode() & 0o077 != 0
        || meta.len() > 16384
    {
        bail!("invalid or insecure publisher state file");
    }
    let mut bytes = Vec::new();
    file.take(16385).read_to_end(&mut bytes)?;
    let state: State = serde_json::from_slice(&bytes)
        .context("publisher state is corrupt; refusing network access")?;
    validate_server(&state.server_url)?;
    uuid::Uuid::parse_str(&state.registration_id)?;
    Ok(state)
}
/// Reuse the installed publisher identity without copying or displaying secrets.
pub fn group_client(dir: &Path) -> Result<crate::group::Client> {
    let state = read_state(dir)?;
    Ok(crate::group::Client::new(
        state.server_url,
        state
            .device_hash
            .context("register Lens before viewing a group")?,
        state
            .device_secret
            .context("register Lens before viewing a group")?,
    ))
}
fn write_state(dir: &Path, state: &State) -> Result<()> {
    private_dir(dir)?;
    let path = dir.join("state.next");
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .custom_flags(OFlags::NOFOLLOW.bits() as i32)
        .open(&path)?;
    file.set_permissions(fs::Permissions::from_mode(0o600))?;
    file.write_all(&serde_json::to_vec(state)?)?;
    file.sync_all()?;
    fs::rename(path, dir.join("state.json"))?;
    fs::File::open(dir)?.sync_all()?;
    Ok(())
}
fn validate_server(base: &str) -> Result<()> {
    let uri: ureq::http::Uri = base.parse().context("invalid server URL")?;
    if uri.scheme_str() != Some("https")
        || uri.host().is_none()
        || uri.authority().is_some_and(|a| a.as_str().contains('@'))
        || uri.query().is_some()
        || !["", "/"].contains(&uri.path())
    {
        bail!("server URL must be an HTTPS origin, without credentials, path or query");
    }
    Ok(())
}
fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .https_only(true)
        .max_redirects(0)
        .max_response_header_size(16384)
        .proxy(None)
        .timeout_global(Some(Duration::from_secs(20)))
        .timeout_connect(Some(Duration::from_secs(5)))
        .build()
        .into()
}
fn deadline(gate: &Gate) -> Instant {
    Instant::now()
        .checked_add(remaining(gate))
        .unwrap_or_else(|| Instant::now() + Duration::from_secs(100 * 365 * 86400))
}
fn remaining(gate: &Gate) -> Duration {
    Duration::from_millis(gate.not_before_ms.saturating_sub(wall_ms()))
}

/// Explicit one-attempt registration. The setup code is never written to state.
pub fn register(dir: &Path, base: &str, name: &str, code: &str, refresh: bool) -> Result<()> {
    register_inner(dir, base, name, code, refresh, false)
}

/// Refresh at the saved HTTPS origin, proving the existing identity when present.
pub fn authenticated_refresh(dir: &Path, base: &str, name: &str, code: &str) -> Result<()> {
    register_inner(dir, base, name, code, true, true)
}

fn register_inner(
    dir: &Path,
    base: &str,
    name: &str,
    code: &str,
    refresh: bool,
    prove_identity: bool,
) -> Result<()> {
    private_dir(dir)?;
    validate_server(base)?;
    let _lock = ipc::singleton(&dir.join("publisher.lock"))?;
    let state_path = dir.join("state.json");
    let mut state = if state_path.symlink_metadata().is_ok() {
        read_state(dir)?
    } else {
        State {
            server_url: base.trim_end_matches('/').into(),
            registration_id: uuid::Uuid::new_v4().to_string(),
            device_hash: None,
            device_secret: None,
            syslog_upload: false,
            syslog_reason: "not configured".into(),
            syslog_token: None,
            gate: Gate::default(),
            registration_gate: None,
        }
    };
    if state.device_secret.is_some() && !refresh {
        bail!("already registered; existing credentials retained");
    }
    if state.server_url != base.trim_end_matches('/') {
        bail!("pending registration belongs to another origin");
    }
    if name.is_empty() || name.len() > 255 || code.trim().is_empty() || code.len() > 4096 {
        bail!("invalid registration input");
    }
    let gate = state.registration_gate();
    if gate.not_before_ms > wall_ms() {
        bail!(
            "registration cooldown active; retry in {} seconds",
            remaining(gate).as_secs()
        );
    }
    gate.halted = false;
    // Store enrolment identity and reserve a slot BEFORE making a potentially ambiguous request.
    gate.reserve_attempt(wall_ms());
    write_state(dir, &state)?;
    let code = code.trim();
    let body = serde_json::to_vec(&serde_json::json!({
        "provisioning_key": code,
        "name": name,
        "registration_id": state.registration_id,
        "expected_device_hash": state.device_hash,
    }))?;
    let result = send_registration(
        &agent(),
        &format!("{}/device-gateway/lens/provision/", state.server_url),
        prove_identity,
        state.device_secret.as_deref(),
        &body,
    );
    let mut response = match result {
        Ok(response) => response,
        Err(_) => {
            state.registration_gate().failure(wall_ms(), None);
            write_state(dir, &state)?;
            bail!(
                "registration transport failed; credentials and code were not logged; retry only after cooldown"
            );
        }
    };
    let status = response.status().as_u16();
    let outcome = state.registration_gate().status(
        status,
        response
            .headers()
            .get("Retry-After")
            .and_then(|v| v.to_str().ok()),
        response.headers().get("Date").and_then(|v| v.to_str().ok()),
        wall_ms(),
    );
    write_state(dir, &state)?;
    if outcome != Outcome::Accepted {
        bail!("registration rejected (HTTP {status}); cooldown recorded, no automatic retry");
    }
    let response_body = response
        .body_mut()
        .with_config()
        .limit(16384)
        .read_to_vec()?;
    let json: serde_json::Value = serde_json::from_slice(&response_body)?;
    if json.get("registration_id").and_then(|v| v.as_str()) != Some(state.registration_id.as_str())
    {
        state.registration_gate().halted = true;
        state.gate.halted = true;
        write_state(dir, &state)?;
        bail!(
            "server does not confirm idempotent Lens registration; upgrade the backend before retrying"
        );
    }
    let hash = json
        .get("hash_id")
        .and_then(|v| v.as_str())
        .context("registration omitted host identity")?;
    let secret = json
        .get("device_secret")
        .and_then(|v| v.as_str())
        .context("registration omitted credentials")?;
    if hash.len() != 64
        || !hash.bytes().all(|c| c.is_ascii_hexdigit())
        || secret.len() < 32
        || secret.len() > 512
        || !secret
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
    {
        bail!("invalid registration response");
    }
    if state
        .device_hash
        .as_deref()
        .is_some_and(|expected| expected != hash)
    {
        state.registration_gate().halted = true;
        state.gate.halted = true;
        write_state(dir, &state)?;
        bail!("registration changed existing host identity; refusing replacement");
    }
    state.syslog_token = json
        .get("syslog_token")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    state.device_hash = Some(hash.into());
    state.device_secret = Some(secret.into());
    state.gate.halted = false;
    write_state(dir, &state)?;
    println!("Lens registered. Reporting services remain stopped until explicitly enabled.");
    Ok(())
}

fn send_registration(
    agent: &ureq::Agent,
    url: &str,
    prove_identity: bool,
    existing_secret: Option<&str>,
    body: &[u8],
) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
    let mut request = agent.post(url).header("Content-Type", "application/json");
    if let Some(secret) = existing_secret.filter(|_| prove_identity) {
        request = request.header("Authorization", format!("ApiKey {secret}"));
    }
    request.send(body)
}

fn send_upload(
    agent: &ureq::Agent,
    url: &str,
    secret: &str,
    body: &[u8],
    gate: &mut Gate,
) -> Outcome {
    let response = agent
        .post(url)
        .header("Authorization", format!("ApiKey {secret}"))
        .header("Content-Type", "application/json")
        .send(body);
    match response {
        Ok(response) => {
            let status = response.status().as_u16();
            gate.observe_interval(
                response
                    .headers()
                    .get(INTERVAL_HEADER)
                    .and_then(|v| v.to_str().ok()),
            );
            let outcome = gate.status(
                status,
                response
                    .headers()
                    .get("Retry-After")
                    .and_then(|v| v.to_str().ok()),
                response.headers().get("Date").and_then(|v| v.to_str().ok()),
                wall_ms(),
            );
            if outcome != Outcome::Accepted {
                eprintln!("Lens upload HTTP {status}; policy {outcome:?}");
            }
            outcome
        }
        Err(_) => {
            gate.failure(wall_ms(), None);
            eprintln!("Lens transport failure; backing off");
            Outcome::Retry
        }
    }
}

pub fn run(dir: PathBuf, pipe: PathBuf) -> Result<()> {
    private_dir(&dir)?;
    let _lock = ipc::singleton(&dir.join("publisher.lock"))?;
    let mut state = read_state(&dir)?;
    let hash = state
        .device_hash
        .as_deref()
        .context("register Lens before starting the publisher")?
        .to_owned();
    let secret = state
        .device_secret
        .as_deref()
        .context("registration credentials missing")?
        .to_owned();
    let stop = crate::stop_flag()?;
    let queue = Arc::new(Mutex::new(Ring::default()));
    let reader_stop = stop.clone();
    let reader_queue = queue.clone();
    let syslog_upload = state.syslog_upload;
    let syslog_reason = state.syslog_reason.clone();
    let reader = std::thread::spawn(move || -> Result<()> {
        let mut reader = ipc::Reader::open(&pipe)?;
        while !reader_stop.load(Ordering::Relaxed) {
            let now = wall_ms();
            let reports = reader.read(now)?;
            let mut queue = reader_queue
                .lock()
                .map_err(|_| anyhow::anyhow!("report queue poisoned"))?;
            queue.prune(now, Instant::now());
            for mut report in reports {
                prepare_upload(&mut report, syslog_upload, &syslog_reason)?;
                queue.push(report, now, Instant::now())?;
            }
            drop(queue);
            wait(&reader_stop, Duration::from_millis(50));
        }
        Ok(())
    });
    let result = (|| -> Result<()> {
        let agent = agent();
        wait(&stop, startup_delay());
        let mut mono_gate = deadline(&state.gate);
        while !stop.load(Ordering::Relaxed) {
            if reader.is_finished() {
                bail!("report reader stopped; network publishing stopped");
            }
            if state.gate.halted {
                wait(&stop, Duration::from_secs(1));
                continue;
            }
            if !state.gate.ready(wall_ms()) || Instant::now() < mono_gate {
                wait(&stop, Duration::from_millis(200));
                continue;
            }
            let batch = {
                let mut queue = queue
                    .lock()
                    .map_err(|_| anyhow::anyhow!("report queue poisoned"))?;
                if state.gate.interval_ms() > 60_000 {
                    // A server slowdown reduces both request count and sample volume.
                    queue.latest(wall_ms(), Instant::now())
                } else {
                    queue.batch(wall_ms(), Instant::now())
                }
            };
            if batch.is_empty() {
                wait(&stop, Duration::from_millis(200));
                continue;
            }
            state.reserve_upload(wall_ms());
            write_state(&dir, &state)?;
            let body = encode_batch(&batch);
            let outcome = send_upload(
                &agent,
                &format!("{}/device-gateway/lens/{hash}/reports/", state.server_url),
                &secret,
                &body,
                &mut state.gate,
            );
            // Failure to persist a gate ends publishing, rather than permitting a retry storm.
            write_state(&dir, &state)?;
            mono_gate = deadline(&state.gate);
            if matches!(outcome, Outcome::Accepted | Outcome::Discard) {
                queue
                    .lock()
                    .map_err(|_| anyhow::anyhow!("report queue poisoned"))?
                    .remove(&batch);
            }
        }
        Ok(())
    })();
    stop.store(true, Ordering::Relaxed);
    let reader_result = reader
        .join()
        .map_err(|_| anyhow::anyhow!("reader thread panicked"))?;
    result.and(reader_result)
}

/// Local-only configuration. Never accepts remote settings or clears cooldowns.
pub fn configure_syslog(dir: &Path, enabled: bool, reason: &str) -> Result<()> {
    if reason.len() > 255 {
        bail!("configuration reason too long");
    }
    let _lock = ipc::singleton(&dir.join("publisher.lock"))?;
    let mut state = read_state(dir)?;
    state.syslog_upload = enabled;
    state.syslog_reason = reason.to_owned();
    write_state(dir, &state)
}

fn prepare_upload(report: &mut crate::protocol::Report, enabled: bool, reason: &str) -> Result<()> {
    if let Some(object) = report.snapshot.as_object_mut() {
        // Operational reports never carry raw logs. The existing local syslog daemon owns transport.
        object.insert("logs".into(), serde_json::json!([]));
        object.insert("log_sources".into(), serde_json::json!([]));
        object.insert(
            "lens_reporting".into(),
            serde_json::json!({
                "syslog_upload": enabled, "syslog_transport": "rsyslog", "syslog_reason": reason,
                "syslog_severity": "warning", "syslog_max_events_per_minute": 60
            }),
        );
    }
    report.coverage.insert("logs".into(), "unavailable".into());
    while serde_json::to_vec(report)?.len() > crate::protocol::MAX_REPORT_BYTES {
        let mut reduced = false;
        if let Some(object) = report.snapshot.as_object_mut() {
            for value in object.values_mut() {
                if let Some(values) = value.as_array_mut().filter(|values| !values.is_empty()) {
                    values.truncate(values.len() / 2);
                    reduced = true;
                }
            }
        }
        if !reduced {
            bail!("report scalars exceed upload limit");
        }
        for coverage in report.coverage.values_mut() {
            *coverage = "partial".into();
        }
    }
    Ok(())
}

fn valid_syslog_host(host: &str) -> bool {
    host.len() <= 253
        && host
            .rsplit_once('.')
            .is_some_and(|(_, last)| last.bytes().any(|byte| byte.is_ascii_alphabetic()))
        && host.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
}

/// Produce an rsyslog snippet for an administrator to install privately. Does not transmit logs.
pub fn syslog_config(
    dir: &Path,
    ca_file: &str,
    host: Option<&str>,
    port: Option<u16>,
) -> Result<String> {
    let state = read_state(dir)?;
    let host = match host {
        Some(host) => host,
        None if state.server_url == "https://app-api.dataplicity.com" && port.is_none() => {
            "syslog.us.dvcmgr.net"
        }
        None => bail!("set the TLS syslog collector host explicitly for this API origin"),
    };
    let port = port.unwrap_or(6514);
    if !valid_syslog_host(host) || port == 0 {
        bail!("invalid TLS syslog collector host or port");
    }
    let token = state
        .syslog_token
        .as_deref()
        .context("backend omitted logs-only credential; explicitly refresh registration")?;
    if !token.starts_with("lnslog1.")
        || token.len() > 200
        || !token
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'.')
    {
        bail!("invalid syslog credential");
    }
    if !ca_file.starts_with('/')
        || !ca_file
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"/._-".contains(&c))
    {
        bail!("invalid CA bundle path");
    }
    Ok(format!(
        r#"# Managed by Dataplicity Lens. Credentials are logs-only; keep this file private.
template(name="DataplicityLensFrame" type="string"
 string="<%pri%>1 %timestamp:::date-rfc3339% %hostname% %app-name% %procid% - [dataplicity@48577 token=\"{token}\"] %msg:1:4096%\n")
if ($syslogseverity <= 4) then {{
 action(name="DataplicityLensForward" type="omfwd"
  target="{host}" port="{port}" protocol="tcp"
  StreamDriver="gtls" StreamDriverMode="1" StreamDriverAuthMode="x509/name"
  StreamDriverPermittedPeers="{host}" StreamDriver.CAFile="{ca_file}"
  template="DataplicityLensFrame" action.resumeRetryCount="-1"
  action.resumeInterval="60" action.resumeIntervalMax="3600"
  queue.type="FixedArray" queue.size="1000" queue.timeoutEnqueue="0"
  queue.saveOnShutdown="off" queue.dequeueBatchSize="1" queue.dequeueSlowDown="1000000")
}}
"#
    ))
}

pub fn status(dir: &Path) -> Result<()> {
    let state = read_state(dir)?;
    if state.device_hash.is_none() || state.device_secret.is_none() {
        bail!("registration pending");
    }
    if state.gate.halted {
        bail!("publisher halted; explicit credential/backend repair required");
    }
    println!(
        "Registered. Minimum upload interval {} seconds. Next network attempt no earlier than {}.",
        state.gate.interval_ms() / 1000,
        state.gate.not_before_ms
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    struct Directory(PathBuf);
    impl Directory {
        fn new() -> Self {
            let dir =
                std::env::temp_dir().join(format!("lens-publisher-test-{}", uuid::Uuid::new_v4()));
            fs::create_dir(&dir).expect("create fixture directory");
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))
                .expect("private fixture directory");
            Self(dir)
        }
    }
    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn operational_uploads_never_carry_a_parallel_log_stream() {
        let mut report = crate::protocol::fixture(1, 1000);
        report.snapshot["logs"] = serde_json::json!([{"message":"private system log"}]);
        report.snapshot["log_sources"] = serde_json::json!([{"id":"journal"}]);
        prepare_upload(&mut report, false, "existing Agent forwarding").expect("bounded report");
        assert_eq!(report.snapshot["logs"], serde_json::json!([]));
        assert_eq!(report.snapshot["lens_reporting"]["syslog_upload"], false);
        assert_eq!(
            report.snapshot["lens_reporting"]["syslog_reason"],
            "existing Agent forwarding"
        );
        assert!(
            !serde_json::to_string(&report)
                .unwrap()
                .contains("private system log")
        );
    }

    #[test]
    fn rsyslog_uses_its_own_credential_with_verified_tls_and_a_bounded_memory_queue() {
        let dir = Directory::new();
        let mut value = state();
        let token = format!("lnslog1.{}.{}", "a".repeat(64), "b".repeat(64));
        value.syslog_token = Some(token.clone());
        value.server_url = "https://app-api.dataplicity.com".into();
        write_state(&dir.0, &value).unwrap();
        let ca = "/etc/ssl/certs/ca-certificates.crt";
        let config = syslog_config(&dir.0, ca, None, None).unwrap();
        assert!(config.contains(&token));
        assert!(!config.contains(value.device_secret.as_deref().unwrap()));
        assert!(config.contains("x509/name"));
        assert!(config.contains("target=\"syslog.us.dvcmgr.net\" port=\"6514\""));
        assert!(config.contains("queue.size=\"1000\""));
        assert!(config.contains("queue.saveOnShutdown=\"off\""));
        assert!(syslog_config(&dir.0, "/bad/path\" injection", None, None).is_err());
        value.syslog_token = Some("lnslog1.bad\" injection".into());
        write_state(&dir.0, &value).unwrap();
        assert!(syslog_config(&dir.0, ca, None, None).is_err());
    }

    #[test]
    fn custom_origins_require_an_explicit_collector_and_validate_its_exact_tls_peer() {
        let dir = Directory::new();
        let mut value = state();
        value.syslog_token = Some(format!("lnslog1.{}.{}", "a".repeat(64), "b".repeat(64)));
        write_state(&dir.0, &value).unwrap();
        let ca = "/etc/ssl/certs/ca-certificates.crt";
        assert!(syslog_config(&dir.0, ca, None, None).is_err());
        let config = syslog_config(&dir.0, ca, Some("logs.test.invalid"), Some(16514)).unwrap();
        assert!(config.contains("target=\"logs.test.invalid\" port=\"16514\""));
        assert!(config.contains("StreamDriverPermittedPeers=\"logs.test.invalid\""));
        assert!(config.contains("StreamDriverAuthMode=\"x509/name\""));
        assert!(!config.contains("syslog.us.dvcmgr.net"));
        assert!(syslog_config(&dir.0, ca, Some("logs.test.invalid"), Some(0)).is_err());
        for invalid in [
            "*.test.invalid",
            "logs.test.invalid.",
            "192.0.2.1",
            "logs..invalid",
            "logs-.invalid",
            "https://logs.test.invalid",
            "logs.test.invalid:6514",
            "logs.test.invalid\" injection",
        ] {
            assert!(syslog_config(&dir.0, ca, Some(invalid), None).is_err());
        }
    }

    fn state() -> State {
        State {
            server_url: "https://example.invalid".into(),
            registration_id: uuid::Uuid::new_v4().to_string(),
            device_hash: Some("a".repeat(64)),
            device_secret: Some("secret-fixture".repeat(4)),
            syslog_upload: false,
            syslog_reason: "fixture".into(),
            syslog_token: None,
            gate: Gate::default(),
            registration_gate: None,
        }
    }

    #[test]
    fn first_registration_after_upgrade_respects_a_legacy_cooldown() {
        let dir = Directory::new();
        let mut legacy = state();
        legacy.gate.reserve_attempt(wall_ms());
        write_state(&dir.0, &legacy).unwrap();

        let result = authenticated_refresh(&dir.0, &legacy.server_url, "fixture", "opaque");
        assert!(
            result
                .unwrap_err()
                .to_string()
                .starts_with("registration cooldown active")
        );
        let mut saved = read_state(&dir.0).unwrap();
        assert!(saved.registration_gate.is_none());
        assert_eq!(saved.gate.not_before_ms, legacy.gate.not_before_ms);
        saved.gate.observe_interval(Some("14400"));
        assert_eq!(saved.registration_gate().interval_ms(), 60_000);
    }

    #[test]
    fn report_cadence_and_registration_retry_after_remain_independent_on_disk() {
        let dir = Directory::new();
        let now = wall_ms();
        let mut value = state();
        value.gate.observe_interval(Some("14400"));
        // The first upload after reading legacy state begins once its gate is ready.
        value.reserve_upload(now);
        value.gate.success(now);
        write_state(&dir.0, &value).unwrap();

        let mut value = read_state(&dir.0).unwrap();
        assert!(!value.gate.ready(now + 1));
        assert!(value.registration_gate().ready(now + 1));

        let retry = value.registration_gate();
        retry.reserve_attempt(now);
        assert_eq!(retry.status(429, Some("7200"), None, now), Outcome::Retry);
        let retry_at = retry.not_before_ms;
        value.gate.success(now + 1);
        write_state(&dir.0, &value).unwrap();

        let mut value = read_state(&dir.0).unwrap();
        assert_eq!(value.registration_gate().not_before_ms, retry_at);
        assert!(!value.registration_gate().ready(now + 7_200_000 - 1));
        assert!(!value.gate.ready(now + 14_400_000 - 1));
    }

    #[test]
    fn cooldown_and_halt_survive_disk_roundtrip_and_secrets_are_redacted() {
        let dir = Directory::new();
        let mut s = state();
        s.gate.reserve_attempt(1000);
        s.gate.status(429, Some("7200"), None, 1000);
        write_state(&dir.0, &s).expect("persist fixture");
        let loaded = read_state(&dir.0).expect("load fixture");
        assert_eq!(loaded.gate.not_before_ms, s.gate.not_before_ms);
        assert!(!loaded.gate.ready(7_200_999));
        assert!(!format!("{loaded:?}").contains("secret-fixture"));
        s.gate.halted = true;
        write_state(&dir.0, &s).expect("persist halt");
        assert!(read_state(&dir.0).expect("load halt").gate.halted);
        assert_eq!(
            fs::metadata(dir.0.join("state.json"))
                .expect("state metadata")
                .mode()
                & 0o777,
            0o600
        );
    }
    #[test]
    fn insecure_corrupt_or_symlinked_state_fails_closed() {
        let dir = Directory::new();
        write_state(&dir.0, &state()).expect("persist fixture");
        fs::set_permissions(dir.0.join("state.json"), fs::Permissions::from_mode(0o644))
            .expect("change fixture permissions");
        assert!(read_state(&dir.0).is_err());
        fs::remove_file(dir.0.join("state.json")).expect("remove fixture");
        std::os::unix::fs::symlink("nonexistent", dir.0.join("state.json"))
            .expect("fixture symlink");
        assert!(read_state(&dir.0).is_err());
    }
    #[test]
    fn only_https_origins_are_accepted_and_redirects_are_disabled() {
        for url in [
            "http://localhost",
            "https://user:password@example.com",
            "https://example.com/path",
            "https://example.com/?token=secret",
            "file:///etc/passwd",
        ] {
            assert!(validate_server(url).is_err());
        }
        assert!(validate_server("https://example.com").is_ok());
        assert_eq!(agent().config().max_redirects(), 0);
        assert!(agent().config().https_only());
        assert_eq!(agent().config().max_response_header_size(), 16384);
    }
    fn mock_server(response: &'static str) -> (String, std::thread::JoinHandle<Vec<u8>>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback test server");
        let address = listener.local_addr().expect("test address");
        let thread = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept test request");
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .expect("test read timeout");
            let mut bytes = Vec::new();
            let mut buf = [0; 4096];
            while !bytes.windows(4).any(|s| s == b"\r\n\r\n") {
                let n = stream.read(&mut buf).expect("request headers");
                if n == 0 {
                    break;
                }
                bytes.extend_from_slice(&buf[..n]);
            }
            let header_end = bytes
                .windows(4)
                .position(|s| s == b"\r\n\r\n")
                .expect("headers")
                + 4;
            let headers = String::from_utf8_lossy(&bytes[..header_end]);
            let length: usize = headers
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse().expect("length"))
                })
                .unwrap_or(0);
            while bytes.len() < header_end + length {
                let n = stream.read(&mut buf).expect("request body");
                assert!(n > 0);
                bytes.extend_from_slice(&buf[..n]);
            }
            stream.write_all(response.as_bytes()).expect("respond once");
            bytes
        });
        (format!("http://{address}/reports"), thread)
    }
    #[test]
    fn authenticated_refresh_refuses_a_different_origin_before_sending() {
        let dir = Directory::new();
        let original = state();
        write_state(&dir.0, &original).unwrap();
        let error =
            authenticated_refresh(&dir.0, "https://other.example", "server", "opaque").unwrap_err();
        assert!(error.to_string().contains("another origin"));
        assert_eq!(
            read_state(&dir.0).unwrap().device_secret,
            original.device_secret
        );
    }

    #[test]
    fn registration_sends_existing_identity_only_when_requested() {
        let local: ureq::Agent = ureq::Agent::config_builder()
            .proxy(None)
            .timeout_global(Some(Duration::from_secs(3)))
            .build()
            .into();
        for (prove_identity, existing_secret, expected) in [
            (true, Some("fixture"), Some("ApiKey fixture")),
            (true, None, None),
            (false, Some("fixture"), None),
        ] {
            let (url, server) = mock_server(
                "HTTP/1.1 201 Created\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
            let response =
                send_registration(&local, &url, prove_identity, existing_secret, b"{}").unwrap();
            assert_eq!(response.status(), 201);
            let request = String::from_utf8(server.join().expect("server")).unwrap();
            let authorization = request.lines().find_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.eq_ignore_ascii_case("authorization")
                    .then(|| value.trim())
            });
            assert_eq!(authorization, expected);
        }
    }
    #[test]
    fn actual_success_announces_four_hour_interval_without_reading_a_control_body() {
        let (url, server) = mock_server(
            "HTTP/1.1 201 Created\r\nLens-Report-Interval-Seconds: 14400\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
        let local: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .proxy(None)
            .timeout_global(Some(Duration::from_secs(3)))
            .build()
            .into();
        let mut gate = Gate::default();
        let before = wall_ms();
        gate.reserve_attempt(before);
        assert_eq!(
            send_upload(&local, &url, "fixture", b"{}", &mut gate),
            Outcome::Accepted
        );
        assert_eq!(gate.interval_seconds, 14400);
        assert!(!gate.ready(before + 14_400_000 - 1));
        assert!(
            server
                .join()
                .expect("server")
                .starts_with(b"POST /reports ")
        );
    }
    #[test]
    fn actual_429_is_one_request_and_long_retry_after_is_not_capped() {
        let (url, server) = mock_server(
            "HTTP/1.1 429 Too Many Requests\r\nLens-Report-Interval-Seconds: 120\r\nRetry-After: 7200\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
        // Cleartext is confined to this local transport test. Production always uses agent().
        let local: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .proxy(None)
            .timeout_global(Some(Duration::from_secs(3)))
            .build()
            .into();
        let mut gate = Gate::default();
        let before = wall_ms();
        gate.reserve_attempt(before);
        assert_eq!(
            send_upload(&local, &url, "fixture", b"{}", &mut gate),
            Outcome::Retry
        );
        assert!(gate.not_before_ms >= before + 7_200_000);
        assert_eq!(gate.interval_seconds, 120);
        for tick in 0..7200 {
            assert!(!gate.ready(before + tick * 1000));
        }
        assert!(
            server
                .join()
                .expect("server")
                .starts_with(b"POST /reports ")
        );
    }
    #[test]
    fn actual_redirect_does_not_forward_credentials_or_follow_location() {
        let (url, server) = mock_server(
            "HTTP/1.1 307 Temporary Redirect\r\nLocation: http://127.0.0.1:1/never\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
        let local: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .proxy(None)
            .timeout_global(Some(Duration::from_secs(3)))
            .build()
            .into();
        let mut gate = Gate::default();
        assert_eq!(
            send_upload(&local, &url, "fixture", b"{}", &mut gate),
            Outcome::Halt
        );
        assert!(gate.halted);
        assert!(
            server
                .join()
                .expect("server")
                .starts_with(b"POST /reports ")
        );
    }
}

#[cfg(test)]
mod overflow_tests {
    use super::*;
    #[test]
    fn enormous_retry_after_survives_restart_without_instant_overflow_or_early_retry() {
        let gate = Gate {
            not_before_ms: u64::MAX,
            ..Gate::default()
        };
        assert!(deadline(&gate) > Instant::now());
        assert!(!gate.ready(wall_ms()));
    }
}
