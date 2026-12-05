//! mDNS discovery (`_hush._udp`).
//!
//! Each device advertises a random id and a token for its network (`net`, empty before it has one), both renewed
//! every 15 minutes; only the identity's own devices can tell the token is theirs. They dial each other; the TLS
//! handshake then shows which device answered. The device and identity names are advertised only while a device
//! without an identity is nearby (it may want to join), so a passive observer cannot follow a device by them.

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
    // Advertise, re-registering whenever the record changes: a new 15-minute id and token, a join, or names shown
    // or hidden (see `Daemon::advertisement`).
    {
        let (mdns, d) = (mdns.clone(), d.clone());
        tokio::spawn(async move {
            let mut registered: Option<(String, crate::daemon::Advert)> = None;
            loop {
                let ad = d.advertisement();
                if registered.as_ref().map(|r| &r.1) != Some(&ad) {
                    if let Some((full, _)) = registered.take() {
                        let _ = mdns.unregister(&full);
                    }
                    if let Ok(port) = d.local_addr().map(|a| a.port()) {
                        let props = [("key", ad.id.as_str()), ("net", ad.net.as_str()), ("name", ad.name.as_str()), ("idn", ad.identity_name.as_str())];
                        let host = format!("hush-{}.local.", &ad.id[..8]);
                        let info = ServiceInfo::new(SERVICE, &ad.id[..16], &host, "", port, &props[..]).map(|i| i.enable_addr_auto());
                        if let Ok(info) = info {
                            let full = info.get_fullname().to_owned();
                            if mdns.register(info).is_ok() {
                                registered = Some((full, ad.clone()));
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
                    let Some(key) = p.get_property_val_str("key") else { continue };
                    let net = p.get_property_val_str("net").unwrap_or_default();
                    let name = p.get_property_val_str("name").unwrap_or_default();
                    let port = info.get_port();
                    let addrs: Vec<SocketAddr> =
                        info.get_addresses().iter().filter(|a| usable(a)).map(|a| SocketAddr::new(*a, port)).collect();
                    by_full.insert(info.get_fullname().to_owned(), key.to_owned());
                    let identity_name = p.get_property_val_str("idn").unwrap_or_default().to_owned();
                    let rec = Discovered { name: name.to_owned(), identity_name, key: key.to_owned(), net: net.to_owned(), addrs, ours: false };
                    let d = d.clone();
                    handle.spawn(async move { d.note_discovered(rec) });
                }
                ServiceEvent::ServiceRemoved(_, full) => {
                    if let Some(key) = by_full.remove(&full) {
                        d.forget_discovered(&key);
                    }
                }
                _ => {}
            }
        }
    });
}
