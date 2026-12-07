//! QUIC over links that are not IP: Bluetooth LE now, anything that moves small frames between two devices.
//!
//! A [`LinkHub`] is a virtual UDP socket for a second QUIC endpoint. Each link (one BLE connection, say) gets a
//! made-up address, `[fd68:7573:6801::<id>]:1`, so the daemon dials and tracks it like any other peer; QUIC's
//! datagrams are cut into frames that fit the link (`max_frame`, e.g. the BLE ATT MTU minus 3) and put back
//! together on the other side. Everything above is unchanged: the same TLS handshake pinned to device keys, the
//! same trust set, the same sync protocol.
//!
//! The platform side (CoreBluetooth, Android, BlueZ, WinRT) only moves opaque frames:
//!   * [`LinkHub::link_up`] when a link opens, [`LinkHub::link_down`] when it closes,
//!   * [`LinkHub::frame_in`] for every frame received,
//!   * frames to send come out of the receiver returned by [`LinkHub::new`], tagged with their link.
//!
//! Frames on one link must arrive in order (GATT writes and notifications on a connection do); a lost or
//! reordered frame drops its datagram, and QUIC resends it.

use quinn::udp::{RecvMeta, Transmit};
use quinn::{AsyncUdpSocket, UdpPoller};
use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::io::{self, IoSliceMut};
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use tokio::sync::mpsc;

/// The Bluetooth LE layout every platform uses. One device is the peripheral (it advertises `SERVICE`), the
/// other the central (it scans for `SERVICE` and connects):
///   * `PRESENCE`, read: the peripheral's [`presence_token`] (8 bytes), then the longest notification it can
///     send this central (u16, big-endian). A central that does not recognise the token disconnects.
///   * `RX`, write without response: frames from the central to the peripheral.
///   * `TX`, notify: frames from the peripheral to the central.
/// The central dials QUIC once it has subscribed to `TX`; the peripheral reports the link up on that
/// subscription and waits to be dialled.
pub mod ble {
    pub const SERVICE: &str = "7e1a0001-5c6d-4e2f-9b3a-48555348b1e0";
    pub const PRESENCE: &str = "7e1a0002-5c6d-4e2f-9b3a-48555348b1e0";
    pub const RX: &str = "7e1a0003-5c6d-4e2f-9b3a-48555348b1e0";
    pub const TX: &str = "7e1a0004-5c6d-4e2f-9b3a-48555348b1e0";
    /// The largest frame used even when the radio allows more (keeps each write inside one link-layer packet
    /// on most phones).
    pub const MAX_FRAME: usize = 244;
}

/// A link's id, chosen by the platform side (unique while the link is up).
pub type LinkId = u32;

/// The largest QUIC datagram on a link. QUIC needs at least 1200; more only means more frames per datagram.
pub const LINK_MTU: u16 = 1200;

/// Frame header: datagram sequence number, fragment index, fragment count.
const HEADER: usize = 3;

/// The smallest usable frame: BLE's default ATT MTU of 23 leaves 20 bytes.
pub const MIN_FRAME: usize = 20;

const LOCAL: Ipv6Addr = Ipv6Addr::new(0xfd68, 0x7573, 0x6800, 0, 0, 0, 0, 1);

/// The made-up address the daemon uses for a link.
pub fn link_addr(id: LinkId) -> SocketAddr {
    SocketAddr::new(IpAddr::V6(Ipv6Addr::new(0xfd68, 0x7573, 0x6801, 0, 0, 0, (id >> 16) as u16, id as u16)), 1)
}

/// The link behind a made-up address, None for a real one.
pub fn link_of(addr: &SocketAddr) -> Option<LinkId> {
    match addr.ip() {
        IpAddr::V6(v6) => {
            let s = v6.segments();
            (s[0] == 0xfd68 && s[1] == 0x7573 && s[2] == 0x6801 && addr.port() == 1).then(|| (s[6] as u32) << 16 | s[7] as u32)
        }
        _ => None,
    }
}

/// A frame for the platform to send on `link`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outbound {
    pub link: LinkId,
    pub frame: Vec<u8>,
}

struct LinkState {
    max_frame: usize,
    next_seq: u8,
    /// The datagram being put back together.
    partial: Option<Partial>,
}

struct Partial {
    seq: u8,
    count: u8,
    /// The fragment expected next.
    next: u8,
    buf: Vec<u8>,
}

/// Whole datagrams waiting for QUIC to read, across all links.
const MAX_READY: usize = 1024;

#[derive(Default)]
struct Inner {
    links: HashMap<LinkId, LinkState>,
    /// Whole datagrams received, waiting for QUIC to read them.
    ready: VecDeque<(LinkId, Vec<u8>)>,
    reader: Option<Waker>,
}

/// The virtual socket and the platform's handle to it (cheap to clone).
#[derive(Clone)]
pub struct LinkHub {
    inner: Arc<Mutex<Inner>>,
    out: mpsc::UnboundedSender<Outbound>,
}

impl fmt::Debug for LinkHub {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LinkHub").field("links", &self.inner.lock().unwrap().links.len()).finish()
    }
}

impl LinkHub {
    /// The hub and the stream of frames the platform must send.
    pub fn new() -> (Self, mpsc::UnboundedReceiver<Outbound>) {
        let (out, rx) = mpsc::unbounded_channel();
        (Self { inner: Arc::default(), out }, rx)
    }

    /// A link opened; `max_frame` is the largest frame it carries (BLE: the negotiated ATT MTU minus 3).
    pub fn link_up(&self, id: LinkId, max_frame: usize) {
        let max_frame = max_frame.max(MIN_FRAME);
        self.inner.lock().unwrap().links.insert(id, LinkState { max_frame, next_seq: 0, partial: None });
    }

    /// The link closed: what was in flight on it is dropped (QUIC notices the peer is gone).
    pub fn link_down(&self, id: LinkId) {
        self.inner.lock().unwrap().links.remove(&id);
    }

    pub fn is_up(&self, id: LinkId) -> bool {
        self.inner.lock().unwrap().links.contains_key(&id)
    }

    /// A frame arrived on `id`.
    pub fn frame_in(&self, id: LinkId, frame: &[u8]) {
        if frame.len() < HEADER {
            return;
        }
        let (seq, idx, count, body) = (frame[0], frame[1], frame[2], &frame[HEADER..]);
        if count == 0 || idx >= count {
            return;
        }
        let mut g = self.inner.lock().unwrap();
        let Some(link) = g.links.get_mut(&id) else { return };
        if idx == 0 {
            link.partial = Some(Partial { seq, count, next: 0, buf: Vec::with_capacity(count as usize * body.len()) });
        }
        match &mut link.partial {
            Some(p) if p.seq == seq && p.count == count && p.next == idx => {
                p.buf.extend_from_slice(body);
                p.next += 1;
            }
            _ => {
                // Out of order, or part of a datagram whose start was lost: drop it; QUIC resends.
                link.partial = None;
                return;
            }
        }
        if idx + 1 == count {
            let buf = link.partial.take().map(|p| p.buf).unwrap_or_default();
            // Bounded: a device that floods the link loses datagrams instead of growing memory (L6). QUIC resends,
            // and our own outbound frames are already bounded by QUIC's congestion window.
            if buf.len() <= LINK_MTU as usize + 64 && g.ready.len() < MAX_READY {
                g.ready.push_back((id, buf));
                if let Some(w) = g.reader.take() {
                    w.wake();
                }
            }
        }
    }

    fn send_datagram(&self, id: LinkId, data: &[u8]) -> io::Result<()> {
        let mut g = self.inner.lock().unwrap();
        let link = g.links.get_mut(&id).ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "link is down"))?;
        let body = link.max_frame - HEADER;
        let count = data.len().div_ceil(body);
        if count > u8::MAX as usize {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "datagram too large for this link"));
        }
        let seq = link.next_seq;
        link.next_seq = link.next_seq.wrapping_add(1);
        drop(g);
        for (i, chunk) in data.chunks(body).enumerate() {
            let mut frame = Vec::with_capacity(HEADER + chunk.len());
            frame.extend_from_slice(&[seq, i as u8, count as u8]);
            frame.extend_from_slice(chunk);
            self.out.send(Outbound { link: id, frame }).map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "link driver is gone"))?;
        }
        Ok(())
    }
}

impl AsyncUdpSocket for LinkHub {
    fn create_io_poller(self: Arc<Self>) -> Pin<Box<dyn UdpPoller>> {
        Box::pin(AlwaysWritable)
    }

    fn try_send(&self, t: &Transmit) -> io::Result<()> {
        let Some(id) = link_of(&t.destination) else {
            return Err(io::Error::new(io::ErrorKind::AddrNotAvailable, "not a link address"));
        };
        match t.segment_size {
            Some(seg) => t.contents.chunks(seg).try_for_each(|d| self.send_datagram(id, d)),
            None => self.send_datagram(id, t.contents),
        }
    }

    fn poll_recv(&self, cx: &mut Context, bufs: &mut [IoSliceMut<'_>], meta: &mut [RecvMeta]) -> Poll<io::Result<usize>> {
        let mut g = self.inner.lock().unwrap();
        let mut n = 0;
        while n < bufs.len().min(meta.len()) {
            let Some((id, d)) = g.ready.pop_front() else { break };
            let len = d.len().min(bufs[n].len());
            bufs[n][..len].copy_from_slice(&d[..len]);
            meta[n] = RecvMeta { addr: link_addr(id), len, stride: len, ecn: None, dst_ip: Some(IpAddr::V6(LOCAL)) };
            n += 1;
        }
        if n > 0 {
            return Poll::Ready(Ok(n));
        }
        g.reader = Some(cx.waker().clone());
        Poll::Pending
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        Ok(SocketAddr::new(IpAddr::V6(LOCAL), 1))
    }

    fn may_fragment(&self) -> bool {
        false // we fragment ourselves; QUIC must not probe for a bigger path MTU
    }
}

/// Sending never blocks: frames queue for the platform, which paces them to the radio.
#[derive(Debug)]
struct AlwaysWritable;

impl UdpPoller for AlwaysWritable {
    fn poll_writable(self: Pin<&mut Self>, _cx: &mut Context) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

/// The token a device shows on its link so others can tell, before any handshake, whether it is one of theirs.
/// It changes every 15 minutes and is keyed by a secret only the identity's current members hold (the engine derives
/// it from the vault key), so it cannot be used to follow a device around, even by a device removed earlier.
pub fn presence_token(secret: &[u8; 32], unix_secs: u64) -> [u8; 8] {
    use sha2::{Digest, Sha256};
    let window = unix_secs / 900;
    let mut h = Sha256::new();
    h.update(b"hush.link.presence.v2");
    h.update(secret);
    h.update(window.to_be_bytes());
    let d = h.finalize();
    let mut t = [0u8; 8];
    t.copy_from_slice(&d[..8]);
    t
}

/// Whether `token` is ours now (or in the previous or next window, for clocks that disagree a little).
pub fn presence_matches(secret: &[u8; 32], unix_secs: u64, token: &[u8]) -> bool {
    [unix_secs.saturating_sub(900), unix_secs, unix_secs + 900].iter().any(|t| presence_token(secret, *t)[..] == *token)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_round_trip_and_real_ones_are_not_links() {
        for id in [0, 1, 0xffff, 0x1_0000, u32::MAX] {
            assert_eq!(link_of(&link_addr(id)), Some(id));
        }
        assert_eq!(link_of(&"192.168.1.2:4433".parse().unwrap()), None);
        assert_eq!(link_of(&"[fe80::1]:1".parse().unwrap()), None);
    }

    #[tokio::test]
    async fn datagrams_are_cut_to_the_link_and_put_back_together() {
        let (a, mut a_out) = LinkHub::new();
        let (b, _b_out) = LinkHub::new();
        a.link_up(7, 23);
        b.link_up(9, 23);
        let data: Vec<u8> = (0..1200u32).map(|i| i as u8).collect();
        a.send_datagram(7, &data).unwrap();
        let mut frames = Vec::new();
        while let Ok(o) = a_out.try_recv() {
            assert_eq!(o.link, 7);
            assert!(o.frame.len() <= 23);
            frames.push(o.frame);
        }
        assert_eq!(frames.len(), 1200usize.div_ceil(20));
        for f in &frames {
            b.frame_in(9, f);
        }
        let g = b.inner.lock().unwrap();
        assert_eq!(g.ready.front().map(|(id, d)| (*id, d.as_slice())), Some((9, data.as_slice())));
    }

    #[tokio::test]
    async fn a_lost_fragment_drops_only_its_datagram() {
        let (a, mut out) = LinkHub::new();
        let (b, _) = LinkHub::new();
        a.link_up(1, 100);
        b.link_up(1, 100);
        a.send_datagram(1, &[1u8; 300]).unwrap();
        a.send_datagram(1, &[2u8; 300]).unwrap();
        let frames: Vec<Vec<u8>> = std::iter::from_fn(|| out.try_recv().ok().map(|o| o.frame)).collect();
        for (i, f) in frames.iter().enumerate() {
            if i != 1 {
                b.frame_in(1, f); // lose the second fragment of the first datagram
            }
        }
        let g = b.inner.lock().unwrap();
        assert_eq!(g.ready.len(), 1);
        assert_eq!(g.ready[0].1, vec![2u8; 300]);
    }

    #[test]
    fn presence_tokens_rotate_and_need_the_identity() {
        let (id, other) = ([7u8; 32], [8u8; 32]);
        let now = 1_800_000_000;
        let t = presence_token(&id, now);
        assert!(presence_matches(&id, now + 300, &t), "a slightly different clock still matches");
        assert!(!presence_matches(&other, now, &t), "another identity's token does not");
        assert_ne!(t, presence_token(&id, now + 3600), "it changes over time");
    }
}
