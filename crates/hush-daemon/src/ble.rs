//! Bluetooth LE links on desktops: the BLE central side, through btleplug (CoreBluetooth on macOS, BlueZ on
//! Linux, WinRT on Windows). It scans for Hush's service, reads the presence token, connects to devices of this
//! identity only, and moves frames between the radio and the daemon's link hub. The layout is in
//! `hush_net::link::ble`. Phones are the peripheral side (their apps drive the radio through hush-ffi).

use crate::daemon::Daemon;
use btleplug::api::{Central as _, CentralEvent, Characteristic, Manager as _, Peripheral as _, ScanFilter, WriteType};
use btleplug::platform::{Adapter, Manager, Peripheral, PeripheralId};
use futures_util::StreamExt;
use hush_net::link::{ble, LinkId};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use uuid::Uuid;

fn uuid(s: &str) -> Uuid {
    Uuid::parse_str(s).expect("valid UUID constant")
}

#[derive(Default)]
struct State {
    /// Up links: the peripheral and its RX characteristic, to write frames to.
    links: HashMap<LinkId, (Peripheral, Characteristic)>,
    by_device: HashMap<PeripheralId, LinkId>,
    /// Devices being connected right now.
    busy: HashMap<PeripheralId, Instant>,
    /// Devices that showed another identity's token (or none): left alone for a while.
    strangers: HashMap<PeripheralId, Instant>,
}

static NEXT: AtomicU32 = AtomicU32::new(1);

pub fn spawn(d: Daemon) {
    tokio::spawn(async move {
        if let Err(e) = run(d).await {
            eprintln!("hushd: Bluetooth links are off: {e}");
        }
    });
}

async fn run(d: Daemon) -> Result<(), String> {
    let mut frames = d.take_link_frames().ok_or("another link driver is attached")?;
    let manager = Manager::new().await.map_err(|e| e.to_string())?;
    let adapter = manager.adapters().await.map_err(|e| e.to_string())?.into_iter().next().ok_or("no Bluetooth adapter")?;
    let state = Arc::new(Mutex::new(State::default()));

    // Frames out: to the peripheral's RX, in order, one link at a time per frame.
    let st = state.clone();
    tokio::spawn(async move {
        while let Some(o) = frames.recv().await {
            let target = st.lock().unwrap().links.get(&o.link).cloned();
            if let Some((p, rx)) = target {
                // Without response: fast; a frame the stack drops is resent by QUIC.
                let _ = p.write(&rx, &o.frame, WriteType::WithoutResponse).await;
            }
        }
    });

    let mut events = adapter.events().await.map_err(|e| e.to_string())?;
    adapter.start_scan(ScanFilter { services: vec![uuid(ble::SERVICE)] }).await.map_err(|e| e.to_string())?;
    eprintln!("hushd: looking for your devices over Bluetooth");
    while let Some(ev) = events.next().await {
        match ev {
            CentralEvent::DeviceDiscovered(id) | CentralEvent::DeviceUpdated(id) | CentralEvent::ServicesAdvertisement { id, .. } => {
                // The scan filter is a hint: BlueZ and Windows also report devices they already know (headphones,
                // watches), and connecting to those makes them ask to pair. Only a device that advertises the Hush
                // service is worth a connection.
                if !d.initialized() || !advertises_hush(&adapter, &id).await || !worth_trying(&state, &id) {
                    continue;
                }
                let (d, adapter, state) = (d.clone(), adapter.clone(), state.clone());
                tokio::spawn(async move {
                    let r = connect(&d, &adapter, &id, &state).await;
                    state.lock().unwrap().busy.remove(&id);
                    if let Err(e) = r {
                        if let Ok(p) = adapter.peripheral(&id).await {
                            let _ = p.disconnect().await;
                        }
                        eprintln!("hushd: Bluetooth: {e}");
                    }
                });
            }
            CentralEvent::DeviceDisconnected(id) => {
                let link = {
                    let mut g = state.lock().unwrap();
                    let l = g.by_device.remove(&id);
                    if let Some(l) = l {
                        g.links.remove(&l);
                    }
                    l
                };
                if let Some(l) = link {
                    d.link_down(l);
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Whether the device's latest advertisement lists the Hush service.
async fn advertises_hush(adapter: &Adapter, id: &PeripheralId) -> bool {
    let Ok(p) = adapter.peripheral(id).await else { return false };
    matches!(p.properties().await, Ok(Some(props)) if props.services.contains(&uuid(ble::SERVICE)))
}

/// Not already linked or being linked, and not a stranger seen in the last 15 minutes.
fn worth_trying(state: &Arc<Mutex<State>>, id: &PeripheralId) -> bool {
    let mut g = state.lock().unwrap();
    // Forget what no longer matters, so every device that ever passed by does not stay in memory (L14).
    g.busy.retain(|_, t| t.elapsed() < Duration::from_secs(30));
    g.strangers.retain(|_, t| t.elapsed() < Duration::from_secs(900));
    if g.strangers.len() > 1024 {
        g.strangers.clear();
    }
    if g.by_device.contains_key(id) || g.busy.get(id).is_some_and(|t| t.elapsed() < Duration::from_secs(30)) {
        return false;
    }
    if g.strangers.get(id).is_some_and(|t| t.elapsed() < Duration::from_secs(900)) {
        return false;
    }
    g.busy.insert(id.clone(), Instant::now());
    true
}

async fn connect(d: &Daemon, adapter: &Adapter, id: &PeripheralId, state: &Arc<Mutex<State>>) -> Result<(), String> {
    let p = adapter.peripheral(id).await.map_err(|e| e.to_string())?;
    if !p.is_connected().await.unwrap_or(false) {
        p.connect_with_timeout(Duration::from_secs(10)).await.map_err(|e| format!("connect: {e}"))?;
    }
    p.discover_services_with_timeout(Duration::from_secs(10)).await.map_err(|e| format!("services: {e}"))?;
    let find = |u: &str| p.characteristics().into_iter().find(|c| c.uuid == uuid(u) && c.service_uuid == uuid(ble::SERVICE));
    let (Some(presence), Some(rx), Some(tx)) = (find(ble::PRESENCE), find(ble::RX), find(ble::TX)) else {
        state.lock().unwrap().strangers.insert(id.clone(), Instant::now());
        return Err("not a Hush device".into());
    };
    let v = p.read(&presence).await.map_err(|e| format!("presence: {e}"))?;
    if v.len() < 8 || !d.presence_matches(&v[..8]) {
        state.lock().unwrap().strangers.insert(id.clone(), Instant::now());
        let _ = p.disconnect().await;
        return Ok(()); // someone else's Hush: not ours to talk to
    }
    let theirs = if v.len() >= 10 { u16::from_be_bytes([v[8], v[9]]) as usize } else { ble::MAX_FRAME };
    let ours = (p.mtu() as usize).saturating_sub(3);
    let max_frame = theirs.min(ours).min(ble::MAX_FRAME).max(hush_net::link::MIN_FRAME);

    let mut notes = p.notifications().await.map_err(|e| e.to_string())?;
    p.subscribe(&tx).await.map_err(|e| format!("subscribe: {e}"))?;
    let link = NEXT.fetch_add(1, Ordering::Relaxed);
    {
        let mut g = state.lock().unwrap();
        g.links.insert(link, (p.clone(), rx));
        g.by_device.insert(id.clone(), link);
    }
    let (d2, tx_uuid) = (d.clone(), uuid(ble::TX));
    let state2 = state.clone();
    let id2 = id.clone();
    tokio::spawn(async move {
        while let Some(n) = notes.next().await {
            if n.uuid == tx_uuid {
                d2.link_frame(link, &n.value);
            }
        }
        // The notification stream ends when the device goes away.
        let mut g = state2.lock().unwrap();
        if g.by_device.get(&id2) == Some(&link) {
            g.by_device.remove(&id2);
            g.links.remove(&link);
            drop(g);
            d2.link_down(link);
        }
    });
    eprintln!("hushd: Bluetooth link to one of your devices (frames up to {max_frame} bytes)");
    d.link_up(link, max_frame, true);
    Ok(())
}
