//! mDNS discovery (`_hush._udp`).
//!
//! Each device advertises its key, a hash of its identity (`net`, empty before it has one) and a
//! name. Devices whose `net` matches ours and whose key we have certified are dialled
//! automatically; everything else is only listed, so a new device can find a network to join.
//! Advertising reveals the device name and a hash of the identity key to the local network.

use crate::daemon::{Daemon, Discovered};
use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

const SERVICE: &str = "_hush._udp.local.";

fn usable(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => !v4.is_loopback() || cfg!(test),
        // Link-local IPv6 needs a scope id we do not carry; skip it.
        IpAddr::V6(v6) => !v6.is_loopback() && (v6.segments()[0] & 0xffc0) != 0xfe80,
    }
}

pub fn spawn(d: Daemon) {
    let Ok(mdns) = ServiceDaemon::new() else {
        eprintln!("mDNS unavailable; devices must be added with `hush peer add`");
        return;
    };
    let me = hex::encode(d.device_key());

    // Advertise, re-registering if our identity (and so `net`) changes after a join.
    {
        let (mdns, d, me) = (mdns.clone(), d.clone(), me.clone());
        tokio::spawn(async move {
            let mut registered: Option<(String, String)> = None; // (fullname, net + identity name)
            loop {
                let st = d.status();
                let net = st.net_id.unwrap_or_default();
                let idn = st.identity_name.unwrap_or_default();
                let advertised = format!("{net}/{idn}");
                if registered.as_ref().map(|r| &r.1) != Some(&advertised) {
                    if let Some((full, _)) = registered.take() {
                        let _ = mdns.unregister(&full);
                    }
                    if let Ok(port) = d.local_addr().map(|a| a.port()) {
                        let props = [("key", me.as_str()), ("net", net.as_str()), ("name", d.inner.cfg.device_name.as_str()), ("idn", idn.as_str())];
                        let host = format!("hush-{}.local.", &me[..8]);
                        let info = ServiceInfo::new(SERVICE, &me[..16], &host, "", port, &props[..]).map(|i| i.enable_addr_auto());
                        if let Ok(info) = info {
                            let full = info.get_fullname().to_owned();
                            if mdns.register(info).is_ok() {
                                registered = Some((full, advertised.clone()));
                            }
                        }
                    }
                }
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        });
    }

    // Browse on a blocking thread; the mDNS receiver is a synchronous channel.
    let Ok(rx) = mdns.browse(SERVICE) else { return };
    let handle = tokio::runtime::Handle::current();
    std::thread::spawn(move || {
        let _keep = mdns; // keep the mDNS daemon alive for as long as we browse
        let mut by_full: HashMap<String, String> = HashMap::new();
        while let Ok(ev) = rx.recv() {
            match ev {
                ServiceEvent::ServiceResolved(info) => {
                    let p = info.get_properties();
                    let (Some(key), Some(net), Some(name)) =
                        (p.get_property_val_str("key"), p.get_property_val_str("net"), p.get_property_val_str("name"))
                    else {
                        continue;
                    };
                    if key == me {
                        continue;
                    }
                    let port = info.get_port();
                    let addrs: Vec<SocketAddr> =
                        info.get_addresses().iter().filter(|a| usable(a)).map(|a| SocketAddr::new(*a, port)).collect();
                    by_full.insert(info.get_fullname().to_owned(), key.to_owned());
                    let identity_name = p.get_property_val_str("idn").unwrap_or_default().to_owned();
                    let rec = Discovered { name: name.to_owned(), identity_name, key: key.to_owned(), net: net.to_owned(), addrs: addrs.clone() };
                    let d = d.clone();
                    let (key, name, net) = (key.to_owned(), name.to_owned(), net.to_owned());
                    handle.spawn(async move {
                        d.inner.discovered.lock().unwrap().insert(key.clone(), rec);
                        let ours = d.status().net_id.map(|n| n == net).unwrap_or(false);
                        if ours {
                            if let Some(k) = hex::decode(&key).ok().and_then(|v| <[u8; 32]>::try_from(v).ok()) {
                                d.note_peer(k, name, addrs);
                            }
                        }
                    });
                }
                ServiceEvent::ServiceRemoved(_, full) => {
                    if let Some(key) = by_full.remove(&full) {
                        d.inner.discovered.lock().unwrap().remove(&key);
                    }
                }
                _ => {}
            }
        }
    });
}
