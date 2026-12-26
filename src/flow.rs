//! Optional link to one other PC on the local network. Resting the pointer against a screen edge
//! moves the linked devices to that PC and sends the clipboard text along.
//!
//! No thread or socket exists until [`FlowService::start`] is given a ready configuration.
//!
//! Clipboard text is sealed with AES-256-GCM under a key derived from the shared pairing key. The
//! receiver issues a random challenge for every transfer, so a captured one cannot be replayed.

use crate::types::{FlowConfig, FlowEdge};
use std::{
    ffi::c_void,
    io::{self, Read, Write},
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};
use windows::{
    core::w,
    Win32::{
        Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND, POINT},
        Security::Cryptography::*,
        System::{DataExchange::*, Memory::*},
        UI::{
            Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON},
            Shell::{SHQueryUserNotificationState, QUNS_RUNNING_D3D_FULL_SCREEN},
            WindowsAndMessaging::{
                GetCursorPos, GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_XVIRTUALSCREEN,
            },
        },
    },
};

const MAGIC: &[u8; 4] = b"LFF1";
const SALT: &[u8] = b"LogiFeather Flow v1";
const KEY_ITERATIONS: u64 = 200_000;
const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;
const MAX_TEXT: usize = 1 << 20;
const ACCEPTED: u8 = 1;

const TICK: Duration = Duration::from_millis(30);
const DWELL: Duration = Duration::from_millis(180);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(1);
const TRANSFER_TIMEOUT: Duration = Duration::from_secs(3);
const BIND_TIMEOUT: Duration = Duration::from_secs(5);

const CF_UNICODETEXT: u32 = 13;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FlowEvent {
    /// Move the linked devices to this 0-based host slot.
    HandOff {
        host_index: u8,
    },
    Status(String),
}

/// Running link. Dropping it ends the background thread within a few seconds at most.
pub struct FlowService {
    config: FlowConfig,
    stop: Arc<AtomicBool>,
}

impl FlowService {
    /// Returns `None` unless the configuration is enabled and complete.
    pub fn start(
        config: &FlowConfig,
        on_event: impl Fn(FlowEvent) + Send + 'static,
    ) -> Option<Self> {
        if !config.is_ready() {
            return None;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let worker = Worker {
            config: config.clone(),
            stop: stop.clone(),
            on_event: Box::new(on_event),
        };
        thread::Builder::new()
            .name("flow".into())
            .stack_size(192 * 1024)
            .spawn(move || worker.run())
            .ok()?;
        Some(Self {
            config: config.clone(),
            stop,
        })
    }

    /// The configuration this link runs with, for deciding whether it needs a restart.
    pub fn config(&self) -> &FlowConfig {
        &self.config
    }
}

impl Drop for FlowService {
    fn drop(&mut self) {
        // Not joined: a name lookup or connection attempt could block the caller.
        self.stop.store(true, Ordering::Relaxed);
    }
}

struct Worker {
    config: FlowConfig,
    stop: Arc<AtomicBool>,
    on_event: Box<dyn Fn(FlowEvent) + Send>,
}

impl Worker {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    fn emit(&self, event: FlowEvent) {
        if !self.stopped() {
            (self.on_event)(event)
        }
    }

    fn status(&self, text: impl Into<String>) {
        self.emit(FlowEvent::Status(text.into()))
    }

    fn run(&self) {
        let Some(cipher) = Cipher::new(self.config.pairing_key.trim()) else {
            return self.status("Flow is off: encryption is unavailable");
        };
        let listener = if self.config.sync_clipboard {
            let listener = self.listen();
            if listener.is_none() {
                self.status(format!(
                    "Flow cannot receive the clipboard: port {} is in use",
                    self.config.port
                ));
            }
            listener
        } else {
            None
        };
        let mut dwell = EdgeDwell::default();
        while !self.stopped() {
            if let Some(Ok((stream, from))) = listener.as_ref().map(|l| l.accept()) {
                self.receive(stream, from, &cipher);
            }
            let at_edge = cursor_at_edge(self.config.edge);
            if dwell.update(at_edge, dragging(), Instant::now()) && !in_fullscreen_game() {
                if let Some(host_index) = self.config.linked_host_slot {
                    self.emit(FlowEvent::HandOff { host_index });
                }
                if self.config.sync_clipboard {
                    self.push(&cipher);
                }
            }
            thread::sleep(TICK);
        }
    }

    /// Retries for a while because a link that was just stopped may still hold the port.
    fn listen(&self) -> Option<TcpListener> {
        let give_up = Instant::now() + BIND_TIMEOUT;
        while !self.stopped() {
            match TcpListener::bind((Ipv4Addr::UNSPECIFIED, self.config.port)) {
                Ok(listener) => return listener.set_nonblocking(true).ok().map(|()| listener),
                Err(_) if Instant::now() < give_up => thread::sleep(Duration::from_millis(250)),
                Err(_) => break,
            }
        }
        None
    }

    fn receive(&self, stream: TcpStream, from: SocketAddr, cipher: &Cipher) {
        if !is_local(from.ip()) || stream.set_nonblocking(false).is_err() {
            return;
        }
        // Failures are not reported: any machine on the network can cause them.
        if let Ok(text) = receive_text(&mut Timed::new(stream), cipher) {
            write_clipboard(&text);
        }
    }

    fn push(&self, cipher: &Cipher) {
        let Some(text) = read_clipboard() else {
            return;
        };
        if text.len() > MAX_TEXT {
            return self.status("Flow: the clipboard text is too large to send");
        }
        let result = self
            .connect()
            .and_then(|stream| send_text(&mut Timed::new(stream), cipher, &text));
        if let Err(e) = result {
            self.status(match e.kind() {
                io::ErrorKind::PermissionDenied => {
                    "Flow: the other PC refused the clipboard. Check that both use the same key"
                        .to_string()
                }
                _ => format!("Flow: could not reach {}", self.config.peer_host.trim()),
            });
        }
    }

    fn connect(&self) -> io::Result<TcpStream> {
        let mut last = io::Error::from(io::ErrorKind::NotFound);
        for address in (self.config.peer_host.trim(), self.config.port).to_socket_addrs()? {
            if is_local(address.ip()) {
                match TcpStream::connect_timeout(&address, CONNECT_TIMEOUT) {
                    Ok(stream) => return Ok(stream),
                    Err(e) => last = e,
                }
            }
        }
        Err(last)
    }
}

/// Only IPv4 private, link-local and loopback addresses count as the local network.
fn is_local(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(ip) => ip.is_private() || ip.is_link_local() || ip.is_loopback(),
        IpAddr::V6(_) => false,
    }
}

/// Fires once per visit to the edge, after the pointer has rested there for [`DWELL`].
#[derive(Default)]
struct EdgeDwell {
    since: Option<Instant>,
    /// Set by leaving the edge, so a pointer that starts out there does not fire.
    armed: bool,
}

impl EdgeDwell {
    fn update(&mut self, at_edge: bool, blocked: bool, now: Instant) -> bool {
        if !at_edge {
            self.armed = true;
        }
        if !at_edge || blocked {
            self.since = None;
            return false;
        }
        let since = *self.since.get_or_insert(now);
        let fire = self.armed && now.duration_since(since) >= DWELL;
        if fire {
            self.armed = false;
        }
        fire
    }
}

fn touches_edge(edge: FlowEdge, x: i32, left: i32, width: i32) -> bool {
    match edge {
        FlowEdge::Left => x <= left,
        FlowEdge::Right => x >= left + width - 1,
    }
}

fn cursor_at_edge(edge: FlowEdge) -> bool {
    let mut p = POINT::default();
    unsafe {
        GetCursorPos(&mut p).is_ok()
            && touches_edge(
                edge,
                p.x,
                GetSystemMetrics(SM_XVIRTUALSCREEN),
                GetSystemMetrics(SM_CXVIRTUALSCREEN),
            )
    }
}

fn dragging() -> bool {
    [VK_LBUTTON, VK_RBUTTON]
        .iter()
        .any(|key| unsafe { GetAsyncKeyState(key.0.into()) } < 0)
}

fn in_fullscreen_game() -> bool {
    unsafe { SHQueryUserNotificationState() }.is_ok_and(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN)
}

fn random<const N: usize>() -> Option<[u8; N]> {
    let mut bytes = [0; N];
    unsafe {
        BCryptGenRandom(
            BCRYPT_ALG_HANDLE::default(),
            &mut bytes,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    }
    .ok()
    .ok()?;
    Some(bytes)
}

/// Creates a key with 100 bits of randomness, for the user to enter on both PCs.
pub fn generate_pairing_key() -> Option<String> {
    // 32 symbols, without the easily confused I, O, 0 and 1.
    const SYMBOLS: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut key = String::with_capacity(23);
    for (i, byte) in random::<20>()?.into_iter().enumerate() {
        if i > 0 && i % 5 == 0 {
            key.push('-');
        }
        key.push(SYMBOLS[usize::from(byte % 32)].into());
    }
    Some(key)
}

struct Cipher(BCRYPT_KEY_HANDLE);

impl Cipher {
    fn new(pairing_key: &str) -> Option<Self> {
        let mut secret = [0u8; 32];
        let mut handle = BCRYPT_KEY_HANDLE::default();
        unsafe {
            BCryptDeriveKeyPBKDF2(
                BCRYPT_HMAC_SHA256_ALG_HANDLE,
                Some(pairing_key.as_bytes()),
                Some(SALT),
                KEY_ITERATIONS,
                &mut secret,
                0,
            )
            .ok()
            .ok()?;
            BCryptGenerateSymmetricKey(BCRYPT_AES_GCM_ALG_HANDLE, &mut handle, None, &secret, 0)
                .ok()
                .ok()?;
        }
        Some(Self(handle))
    }

    /// Output layout: nonce, tag, ciphertext.
    fn seal(&self, challenge: &[u8; 16], plain: &[u8]) -> Option<Vec<u8>> {
        let mut nonce = random::<NONCE_LEN>()?;
        let mut tag = [0u8; TAG_LEN];
        let mut sealed = vec![0u8; plain.len()];
        let mut written = 0;
        let info = cipher_info(&mut nonce, &mut tag, challenge);
        unsafe {
            BCryptEncrypt(
                self.0,
                Some(plain),
                Some(&info as *const _ as *const c_void),
                None,
                Some(&mut sealed),
                &mut written,
                BCRYPT_FLAGS(0),
            )
        }
        .ok()
        .ok()?;
        Some([&nonce[..], &tag[..], &sealed[..]].concat())
    }

    fn open(&self, challenge: &[u8; 16], message: &[u8]) -> Option<Vec<u8>> {
        if message.len() < NONCE_LEN + TAG_LEN {
            return None;
        }
        let (nonce, rest) = message.split_at(NONCE_LEN);
        let (tag, sealed) = rest.split_at(TAG_LEN);
        let mut nonce: [u8; NONCE_LEN] = nonce.try_into().ok()?;
        let mut tag: [u8; TAG_LEN] = tag.try_into().ok()?;
        let mut plain = vec![0u8; sealed.len()];
        let mut written = 0;
        let info = cipher_info(&mut nonce, &mut tag, challenge);
        unsafe {
            BCryptDecrypt(
                self.0,
                Some(sealed),
                Some(&info as *const _ as *const c_void),
                None,
                Some(&mut plain),
                &mut written,
                BCRYPT_FLAGS(0),
            )
        }
        .ok()
        .ok()?;
        Some(plain)
    }
}

impl Drop for Cipher {
    fn drop(&mut self) {
        unsafe {
            let _ = BCryptDestroyKey(self.0);
        }
    }
}

/// The result points into its arguments, so it must not outlive them.
fn cipher_info(
    nonce: &mut [u8; NONCE_LEN],
    tag: &mut [u8; TAG_LEN],
    challenge: &[u8; 16],
) -> BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO {
    BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO {
        cbSize: std::mem::size_of::<BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO>() as u32,
        dwInfoVersion: 1,
        pbNonce: nonce.as_mut_ptr(),
        cbNonce: NONCE_LEN as u32,
        pbAuthData: challenge.as_ptr().cast_mut(),
        cbAuthData: challenge.len() as u32,
        pbTag: tag.as_mut_ptr(),
        cbTag: TAG_LEN as u32,
        ..Default::default()
    }
}

/// Limits a whole transfer, so a slow sender cannot stall the thread one byte at a time.
struct Timed {
    stream: TcpStream,
    until: Instant,
}

impl Timed {
    fn new(stream: TcpStream) -> Self {
        Self {
            stream,
            until: Instant::now() + TRANSFER_TIMEOUT,
        }
    }

    fn left(&self) -> io::Result<Option<Duration>> {
        match self.until.checked_duration_since(Instant::now()) {
            Some(left) if !left.is_zero() => Ok(Some(left)),
            _ => Err(io::ErrorKind::TimedOut.into()),
        }
    }
}

impl Read for Timed {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.stream.set_read_timeout(self.left()?)?;
        self.stream.read(buf)
    }
}

impl Write for Timed {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.stream.set_write_timeout(self.left()?)?;
        self.stream.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

fn send_text(link: &mut (impl Read + Write), cipher: &Cipher, text: &str) -> io::Result<()> {
    let mut hello = [0u8; 20];
    link.read_exact(&mut hello)?;
    let challenge = hello
        .strip_prefix(MAGIC)
        .and_then(|c| <&[u8; 16]>::try_from(c).ok())
        .ok_or_else(invalid)?;
    let message = cipher
        .seal(challenge, text.as_bytes())
        .ok_or_else(invalid)?;
    link.write_all(&(message.len() as u32).to_be_bytes())?;
    link.write_all(&message)?;
    let mut answer = [0u8; 1];
    // The receiver hangs up without an answer when it cannot authenticate the message.
    match link.read_exact(&mut answer) {
        Ok(()) if answer[0] == ACCEPTED => Ok(()),
        _ => Err(io::ErrorKind::PermissionDenied.into()),
    }
}

fn receive_text(link: &mut (impl Read + Write), cipher: &Cipher) -> io::Result<String> {
    let challenge = random::<16>().ok_or_else(invalid)?;
    link.write_all(&[&MAGIC[..], &challenge[..]].concat())?;
    let mut length = [0u8; 4];
    link.read_exact(&mut length)?;
    let length = u32::from_be_bytes(length) as usize;
    if length > MAX_TEXT + NONCE_LEN + TAG_LEN {
        return Err(invalid());
    }
    let mut message = vec![0u8; length];
    link.read_exact(&mut message)?;
    let plain = cipher.open(&challenge, &message).ok_or_else(invalid)?;
    let text = String::from_utf8(plain).map_err(|_| invalid())?;
    link.write_all(&[ACCEPTED])?;
    Ok(text)
}

struct Clipboard;

impl Clipboard {
    /// Another program may have the clipboard open for a moment.
    fn open() -> Option<Self> {
        for _ in 0..10 {
            if unsafe { OpenClipboard(HWND::default()) }.is_ok() {
                return Some(Self);
            }
            thread::sleep(Duration::from_millis(10));
        }
        None
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

/// Returns nothing for content that its owner marked as private, as password managers do.
fn read_clipboard() -> Option<String> {
    let _clipboard = Clipboard::open()?;
    unsafe {
        for name in [
            w!("ExcludeClipboardContentFromMonitorProcessing"),
            w!("Clipboard Viewer Ignore"),
        ] {
            if IsClipboardFormatAvailable(RegisterClipboardFormatW(name)).is_ok() {
                return None;
            }
        }
        let memory = HGLOBAL(GetClipboardData(CF_UNICODETEXT).ok()?.0);
        let data = GlobalLock(memory) as *const u16;
        if data.is_null() {
            return None;
        }
        let units = std::slice::from_raw_parts(data, GlobalSize(memory) / 2);
        let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
        let text = String::from_utf16_lossy(&units[..end]);
        let _ = GlobalUnlock(memory);
        (!text.is_empty()).then_some(text)
    }
}

fn write_clipboard(text: &str) -> bool {
    let units: Vec<u16> = text
        .encode_utf16()
        .filter(|&u| u != 0)
        .chain(std::iter::once(0))
        .collect();
    let Some(_clipboard) = Clipboard::open() else {
        return false;
    };
    unsafe {
        let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE, units.len() * 2) else {
            return false;
        };
        let data = GlobalLock(memory) as *mut u16;
        if !data.is_null() {
            std::ptr::copy_nonoverlapping(units.as_ptr(), data, units.len());
            let _ = GlobalUnlock(memory);
            // On success the clipboard owns the memory.
            if EmptyClipboard().is_ok()
                && SetClipboardData(CF_UNICODETEXT, HANDLE(memory.0)).is_ok()
            {
                return true;
            }
        }
        let _ = GlobalFree(memory);
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sealed_text_needs_the_same_key_and_challenge() {
        let cipher = Cipher::new("correct horse battery").unwrap();
        let challenge = [7; 16];
        let message = cipher.seal(&challenge, "héllo".as_bytes()).unwrap();
        assert_eq!(
            cipher.open(&challenge, &message).as_deref(),
            Some("héllo".as_bytes())
        );
        assert_eq!(cipher.open(&[8; 16], &message), None);
        let other = Cipher::new("another pairing key").unwrap();
        assert_eq!(other.open(&challenge, &message), None);
        for i in [0, NONCE_LEN, message.len() - 1] {
            let mut damaged = message.clone();
            damaged[i] ^= 1;
            assert_eq!(cipher.open(&challenge, &damaged), None);
        }
        assert_eq!(cipher.open(&challenge, &message[..10]), None);
    }

    fn transfer(sender_key: &str, text: &str) -> (io::Result<()>, io::Result<String>) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let receiver = thread::spawn(move || {
            let cipher = Cipher::new("shared pairing key").unwrap();
            let (stream, _) = listener.accept().unwrap();
            receive_text(&mut Timed::new(stream), &cipher)
        });
        let cipher = Cipher::new(sender_key).unwrap();
        let mut link = Timed::new(TcpStream::connect(address).unwrap());
        let sent = send_text(&mut link, &cipher, text);
        (sent, receiver.join().unwrap())
    }

    #[test]
    fn transfers_over_loopback() {
        let text = "line one\r\nline two ✓".repeat(500);
        let (sent, received) = transfer("shared pairing key", &text);
        sent.unwrap();
        assert_eq!(received.unwrap(), text);

        let (sent, received) = transfer("wrong pairing key!", &text);
        assert_eq!(sent.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        assert!(received.is_err());
    }

    #[test]
    fn edge_fires_once_per_visit() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut dwell = EdgeDwell::default();
        // Already resting at the edge when the link starts.
        assert!(!dwell.update(true, false, at(0)));
        assert!(!dwell.update(true, false, at(500)));
        assert!(!dwell.update(false, false, at(510)));
        assert!(!dwell.update(true, false, at(520)));
        assert!(!dwell.update(true, false, at(690)));
        assert!(dwell.update(true, false, at(700)));
        assert!(!dwell.update(true, false, at(2000)));
        // Dragging restarts the wait.
        dwell.update(false, false, at(2010));
        dwell.update(true, false, at(2020));
        assert!(!dwell.update(true, true, at(2300)));
        assert!(!dwell.update(true, false, at(2310)));
        assert!(dwell.update(true, false, at(2490)));
    }

    #[test]
    fn edges_use_the_whole_desktop() {
        // A second monitor to the left puts the origin at -1920.
        assert!(touches_edge(FlowEdge::Left, -1920, -1920, 4480));
        assert!(!touches_edge(FlowEdge::Left, 0, -1920, 4480));
        assert!(touches_edge(FlowEdge::Right, 2559, -1920, 4480));
        assert!(!touches_edge(FlowEdge::Right, 2558, -1920, 4480));
    }

    #[test]
    fn stays_off_until_configured() {
        let mut config = FlowConfig {
            peer_host: "192.168.1.20".into(),
            pairing_key: generate_pairing_key().unwrap(),
            ..Default::default()
        };
        assert_eq!(config.pairing_key.len(), 23);
        assert!(FlowService::start(&config, |_| {}).is_none());
        config.enabled = true;
        assert!(config.is_ready());
        config.pairing_key = "short".into();
        assert!(FlowService::start(&config, |_| {}).is_none());
    }

    #[test]
    fn only_local_addresses() {
        for (ip, local) in [
            ("192.168.1.9", true),
            ("10.1.2.3", true),
            ("169.254.0.5", true),
            ("8.8.8.8", false),
            ("::1", false),
        ] {
            assert_eq!(is_local(ip.parse().unwrap()), local, "{ip}");
        }
    }
}
