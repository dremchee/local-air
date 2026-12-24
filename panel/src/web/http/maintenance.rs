use super::*;
use crate::services::backup::{self, RestoreStep};
use crate::web::{auth::Permit, diagnostics, online, ota, ota::BUSY, Purpose};

/// The longest pause in a transfer. Wi-Fi can reconnect within it.
const STALL: Duration = Duration::from_secs(30);

struct Upload<'a, R> {
    site: &'a Site,
    permit: &'a Permit,
    deadline: Instant,
    input: R,
}
impl<R: Read> Read for Upload<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let stalled = Instant::now() + STALL;
        loop {
            let now = Instant::now();
            if now >= self.deadline.min(stalled) || !self.site.live() || !self.permit.valid(now) {
                return Err(io::ErrorKind::TimedOut.into());
            }
            match self.input.read(buf) {
                // The socket wakes every few seconds to repeat the checks above.
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) => {}
                result => return result,
            }
        }
    }
}

/// How long the rest of a refused file is read. A peer that has not signed
/// in gets less of a worker's time.
const REFUSED: Duration = Duration::from_secs(60);
const REFUSED_STRANGER: Duration = Duration::from_secs(15);

fn status(e: io::Error) -> u16 {
    match e.kind() {
        io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof => 422,
        io::ErrorKind::PermissionDenied | io::ErrorKind::WouldBlock => 409,
        io::ErrorKind::StorageFull => 507,
        io::ErrorKind::TimedOut => 408,
        _ => 500,
    }
}

impl Site {
    pub(super) fn confirm(&self, peer: String, purpose: Purpose) -> Result<(), u16> {
        let _waiting = Slot::claim(&self.approving).ok_or(429u16)?;
        let (reply, rx) = mpsc::channel();
        let until = Instant::now() + Duration::from_secs(45);
        self.approve.try_send(Approval {
            peer,
            purpose,
            until,
            reply,
        })?;
        if rx.recv_timeout(Duration::from_secs(45)) != Ok(true) || !self.live() {
            return Err(403);
        }
        Ok(())
    }
    pub(super) fn request(&self, permit: Permit, route: String, body: Vec<u8>) -> Reply {
        let (reply, rx) = mpsc::channel();
        let deadline = Instant::now() + Duration::from_secs(3);
        self.send.try_send(Request {
            permit,
            route,
            body,
            deadline,
            reply,
        })?;
        rx.recv_timeout(Duration::from_secs(5))
            .map_err(|_| 503u16)?
    }
    pub(super) fn permit(&self, token: &str) -> Result<Permit, u16> {
        let mut auth = self.auth.lock().map_err(|_| 503u16)?;
        let index = auth.session(token).ok_or(401u16)?;
        Ok(auth.permit(index))
    }
    pub(super) fn download(&self, token: &str) -> Result<String, u16> {
        let permit = self.permit(token)?;
        let _slot = Slot::claim(&BUSY).ok_or(503u16)?;
        if ota::updating(&self.dir) {
            return Err(503);
        }
        let settings = self.request(permit, "backup.snapshot".into(), vec![])?;
        let data = backup::export(&self.dir, &settings)?;
        self.permit(token)?;
        if !self.live() {
            return Err(401);
        }
        String::from_utf8(data).map_err(|_| 500)
    }
    /// Read `left` bytes of a refused file after the reply. A browser reads
    /// the reply only when it has sent the whole file, and closing the socket
    /// with unread data would reset the connection and lose the reply.
    pub(super) fn discard(&self, stream: &mut TcpStream, mut left: u64, status: u16) {
        let _ = stream.shutdown(std::net::Shutdown::Write);
        let limit = match status {
            401 => REFUSED_STRANGER,
            _ => REFUSED,
        };
        let end = Instant::now() + limit;
        let mut buf = [0; 16384];
        while left > 0 && self.live() && Instant::now() < end {
            // An error includes a pause of a few seconds, the socket's timeout.
            match stream.read(&mut buf) {
                Ok(n) if n > 0 => left = left.saturating_sub(n as u64),
                _ => break,
            }
        }
    }
    pub(super) fn binary(&self, req: &Input, peer: String, body: &mut impl Read) -> Reply {
        let permit = self.permit(&req.token)?;
        let _slot = Slot::claim(&BUSY).ok_or(503u16)?;
        let mut upload = Upload {
            site: self,
            permit: &permit,
            deadline: Instant::now() + Duration::from_secs(120),
            input: body,
        };
        if req.route == "/api/ota/upload" {
            return ota::Store::open(&self.dir)
                .map_err(|_| 409u16)?
                .upload(&mut upload, req.len)
                .map_err(status);
        }
        let mut body = vec![0; req.len];
        upload.read_exact(&mut body).map_err(status)?;
        let backup = backup::parse(&body)?;
        drop(body);
        if ota::updating(&self.dir) {
            return Err(503);
        }
        self.confirm(peer, Purpose::Restore)?;
        if !permit.valid(Instant::now()) || !self.live() {
            return Err(401);
        }
        if ota::updating(&self.dir) {
            return Err(503);
        }
        let inserted = backup::restore(&self.dir, backup, |step, profile| {
            let route = match step {
                RestoreStep::Check => "backup.check",
                RestoreStep::Apply => "backup.apply",
            };
            self.request(permit.clone(), route.into(), profile.to_vec())?;
            if step == RestoreStep::Check && (!permit.valid(Instant::now()) || !self.live()) {
                return Err(401);
            }
            Ok(())
        })?;
        Ok(json!({"ok":true,"inserted":inserted}))
    }
    pub(super) fn maintenance(&self, req: Input, peer: String, permit: Permit) -> Reply {
        if req.route == "/api/maintenance" {
            let ota = ota::status(&self.dir);
            return Ok(
                json!({"ota":ota,"online":online::report(&self.dir),"updatesOnBattery":diagnostics::updates_on_battery(),
                "diagnostics":diagnostics::report(&self.dir),
                "backup":!ota::updating(&self.dir)}),
            );
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Selection {
            sequence: u32,
        }
        if matches!(req.route.as_str(), "/api/ota/check" | "/api/ota/download") {
            ota::Store::open(&self.dir).map_err(|_| 409u16)?;
            let sequence = if req.route == "/api/ota/download" {
                Some(
                    serde_json::from_slice::<Selection>(&req.body)
                        .map_err(|_| 422u16)?
                        .sequence,
                )
            } else {
                None
            };
            if !online::request(sequence) {
                return Err(409);
            }
            return Ok(json!({"ok":true}));
        }
        if req.route == "/api/ota/online" {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Online {
                enabled: bool,
            }
            let form: Online = serde_json::from_slice(&req.body).map_err(|_| 422u16)?;
            let _slot = self.reserve_write()?;
            ota::Store::open(&self.dir)
                .map_err(|_| 409u16)?
                .set_online(form.enabled)
                .map_err(status)?;
            return Ok(online::report(&self.dir));
        }
        let _slot = Slot::claim(&BUSY).ok_or(503u16)?;
        let install: Selection = serde_json::from_slice(&req.body).map_err(|_| 422u16)?;
        let store = ota::Store::open(&self.dir).map_err(|_| 409u16)?;
        let release = store.review(install.sequence).map_err(status)?;
        if !diagnostics::can_update() {
            return Err(409);
        }
        self.confirm(
            peer,
            Purpose::Install(format!("{} · #{}", release.version, release.sequence)),
        )?;
        store
            .install(&release, || {
                self.live() && permit.valid(Instant::now()) && diagnostics::can_update()
            })
            .map_err(status)?;
        Ok(json!({"ok":true}))
    }
}
