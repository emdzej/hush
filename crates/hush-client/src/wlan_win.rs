//! Windows WLAN profiles through the WLAN API, in memory: no profile with a password is written to disk (M16).

use std::ffi::c_void;
use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::NetworkManagement::WiFi::{
    WlanCloseHandle, WlanEnumInterfaces, WlanFreeMemory, WlanGetProfile, WlanGetProfileList, WlanOpenHandle, WlanSetProfile,
    WLAN_INTERFACE_INFO, WLAN_INTERFACE_INFO_LIST, WLAN_PROFILE_GET_PLAINTEXT_KEY, WLAN_PROFILE_INFO, WLAN_PROFILE_INFO_LIST,
};

/// Profiles saved for the current user only (as `netsh wlan add profile user=current`).
const WLAN_PROFILE_USER: u32 = 2;

struct Client(HANDLE);

impl Client {
    fn open() -> Result<Self, String> {
        let mut version = 0u32;
        let mut h: HANDLE = std::ptr::null_mut();
        let rc = unsafe { WlanOpenHandle(2, std::ptr::null(), &mut version, &mut h) };
        if rc != 0 {
            return Err(format!("the WLAN service is not available (error {rc})"));
        }
        Ok(Self(h))
    }

    fn interfaces(&self) -> Result<Vec<GUID>, String> {
        let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        let rc = unsafe { WlanEnumInterfaces(self.0, std::ptr::null(), &mut list) };
        if rc != 0 {
            return Err(format!("no Wi-Fi interface (error {rc})"));
        }
        let out = unsafe {
            let n = (*list).dwNumberOfItems as usize;
            let first = (*list).InterfaceInfo.as_ptr();
            (0..n).map(|i| (*first.add(i) as WLAN_INTERFACE_INFO).InterfaceGuid).collect()
        };
        unsafe { WlanFreeMemory(list as *const c_void) };
        Ok(out)
    }

    fn profile_names(&self, iface: &GUID) -> Vec<Vec<u16>> {
        let mut list: *mut WLAN_PROFILE_INFO_LIST = std::ptr::null_mut();
        if unsafe { WlanGetProfileList(self.0, iface, std::ptr::null(), &mut list) } != 0 {
            return Vec::new();
        }
        let out = unsafe {
            let n = (*list).dwNumberOfItems as usize;
            let first = (*list).ProfileInfo.as_ptr();
            (0..n)
                .map(|i| {
                    let p: &WLAN_PROFILE_INFO = &*first.add(i);
                    let len = p.strProfileName.iter().position(|&c| c == 0).unwrap_or(p.strProfileName.len());
                    let mut name = p.strProfileName[..len].to_vec();
                    name.push(0);
                    name
                })
                .collect()
        };
        unsafe { WlanFreeMemory(list as *const c_void) };
        out
    }

    /// A profile's XML, with the key in plain text where Windows allows it.
    fn profile_xml(&self, iface: &GUID, name: &[u16]) -> Option<String> {
        let mut xml: *mut u16 = std::ptr::null_mut();
        let mut flags = WLAN_PROFILE_GET_PLAINTEXT_KEY;
        let mut access = 0u32;
        let rc = unsafe { WlanGetProfile(self.0, iface, name.as_ptr(), std::ptr::null(), &mut xml, &mut flags, &mut access) };
        if rc != 0 || xml.is_null() {
            return None;
        }
        let s = unsafe {
            let len = (0..).take_while(|&i| *xml.add(i) != 0).count();
            String::from_utf16_lossy(std::slice::from_raw_parts(xml, len))
        };
        unsafe { WlanFreeMemory(xml as *const c_void) };
        Some(s)
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        unsafe { WlanCloseHandle(self.0, std::ptr::null()) };
    }
}

/// Every saved profile's XML, on every Wi-Fi interface.
pub fn profiles() -> Result<Vec<String>, String> {
    let c = Client::open()?;
    let mut out = Vec::new();
    for iface in c.interfaces()? {
        for name in c.profile_names(&iface) {
            if let Some(x) = c.profile_xml(&iface, &name) {
                out.push(x);
            }
        }
    }
    Ok(out)
}

/// Save a profile for the current user on every Wi-Fi interface (replacing one of the same name).
pub fn set_profile(xml: &str) -> Result<(), String> {
    let c = Client::open()?;
    let wide: Vec<u16> = xml.encode_utf16().chain(std::iter::once(0)).collect();
    let mut done = false;
    let mut last = 0u32;
    for iface in c.interfaces()? {
        let mut reason = 0u32;
        let rc = unsafe { WlanSetProfile(c.0, &iface, WLAN_PROFILE_USER, wide.as_ptr(), std::ptr::null(), 1, std::ptr::null(), &mut reason) };
        if rc == 0 {
            done = true;
        } else {
            last = reason.max(rc);
        }
    }
    if done { Ok(()) } else { Err(format!("Windows did not accept the network (code {last})")) }
}
