use std::{
    net::UdpSocket,
    path::PathBuf,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

struct TestDir(PathBuf);

impl TestDir {
    fn new() -> std::io::Result<Self> {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("vnox-serverd-{}-{nonce}", std::process::id()));
        std::fs::create_dir_all(&path)?;
        Ok(Self(path))
    }

    fn config(&self, voice_bind: &str, gateway_bind: &str) -> std::io::Result<PathBuf> {
        let config = self.0.join("config.toml");
        std::fs::write(
            &config,
            format!(
                "[node]\nname = \"test\"\naddress = \"127.0.0.1\"\n\n\
                 [gateway]\nbind = \"{gateway_bind}\"\nadmin_bind = \"127.0.0.1:0\"\n\n\
                 [voice]\nbind = \"{voice_bind}\"\n\n\
                 [storage]\ndata_dir = \"{}\"\nsqlite_path = \"{}/test.db\"\n",
                self.0.display(),
                self.0.display()
            ),
        )?;
        Ok(config)
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct RunningServer(Child);

impl Drop for RunningServer {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn unexpected_component_failure_returns_nonzero() -> Result<(), Box<dyn std::error::Error>> {
    let dir = TestDir::new()?;
    let config = dir.config("invalid bind", "127.0.0.1:0")?;
    let config_arg = config.to_string_lossy();
    let output = Command::new(env!("CARGO_BIN_EXE_vnox-serverd"))
        .args(["--config", config_arg.as_ref()])
        .output()?;

    assert!(
        !output.status.success(),
        "serverd must fail when a component exits with an error; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

#[test]
fn invalid_admin_accounts_fail_before_components_start() -> Result<(), Box<dyn std::error::Error>> {
    let dir = TestDir::new()?;
    let config = dir.config("invalid bind", "127.0.0.1:0")?;
    let text = std::fs::read_to_string(&config)?.replace(
        "[gateway]\n",
        "[gateway]\nadmin_account_ids = [\"invalid\"]\n",
    );
    std::fs::write(&config, text)?;
    let config_arg = config.to_string_lossy();

    let output = Command::new(env!("CARGO_BIN_EXE_vnox-serverd"))
        .args(["--config", config_arg.as_ref()])
        .output()?;

    let error = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!output.status.success());
    assert!(
        error.contains("gateway.admin_account_ids must contain Central account UUIDs"),
        "admin config error should be reported before service startup; stderr: {error}"
    );
    assert!(
        !error.contains("VNOX Server starting"),
        "invalid admin config should fail before the daemon starts; stderr: {error}"
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn sigterm_stops_server_successfully() -> Result<(), Box<dyn std::error::Error>> {
    let dir = TestDir::new()?;
    let port = UdpSocket::bind("127.0.0.1:0")?.local_addr()?.port();
    let config = dir.config(&format!("127.0.0.1:{port}"), "127.0.0.1:0")?;
    let config_arg = config.to_string_lossy();
    let child = Command::new(env!("CARGO_BIN_EXE_vnox-serverd"))
        .args(["--config", config_arg.as_ref()])
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()?;
    let mut server = RunningServer(child);
    let address = format!("127.0.0.1:{port}");
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        assert!(
            server.0.try_wait()?.is_none(),
            "server exited before readiness"
        );
        match UdpSocket::bind(&address) {
            Ok(socket) => drop(socket),
            Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => break,
            Err(error) => panic!("could not inspect voice listener: {error}"),
        }
        assert!(Instant::now() < deadline, "voice listener did not start");
        thread::sleep(Duration::from_millis(20));
    }

    let status = Command::new("kill")
        .args(["-TERM", &server.0.id().to_string()])
        .status()?;
    assert!(status.success(), "could not send SIGTERM to serverd");
    assert!(
        server.0.wait()?.success(),
        "SIGTERM should exit successfully"
    );
    Ok(())
}
