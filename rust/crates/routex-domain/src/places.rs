use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::net::IpAddr;
use std::str::FromStr;

use serde::de::Error as DeError;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::DomainError;

pub const MAX_PLACES_PER_APP: usize = 50;
pub const MAX_PLACES: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct IpPrefix {
    pub addr: IpAddr,
    pub bits: u8,
}

impl IpPrefix {
    pub fn parse(text: &str) -> Result<Self, String> {
        let (addr_text, bits_text) = text
            .rsplit_once('/')
            .ok_or_else(|| "missing prefix length".to_string())?;
        let addr = IpAddr::from_str(addr_text).map_err(|_| "invalid prefix address".to_string())?;
        if bits_text.is_empty() || !bits_text.bytes().all(|b| b.is_ascii_digit()) {
            return Err("invalid prefix length".to_string());
        }
        let bits: u16 = bits_text
            .parse()
            .map_err(|_| "invalid prefix length".to_string())?;
        let max = if addr.is_ipv4() { 32 } else { 128 };
        if bits > max {
            return Err("prefix length out of range".to_string());
        }
        Ok(Self {
            addr,
            bits: bits as u8,
        })
    }

    pub fn max_bits(&self) -> u8 {
        if self.addr.is_ipv4() { 32 } else { 128 }
    }

    pub fn is_single_ip(&self) -> bool {
        self.bits == self.max_bits()
    }

    pub fn is4in6(&self) -> bool {
        match self.addr {
            IpAddr::V6(v6) => {
                let octets = v6.octets();
                octets[..10].iter().all(|b| *b == 0) && octets[10] == 0xff && octets[11] == 0xff
            }
            IpAddr::V4(_) => false,
        }
    }

    pub fn masked(&self) -> Self {
        let addr = match self.addr {
            IpAddr::V4(v4) => {
                let n = u32::from(v4);
                let mask = if self.bits == 0 {
                    0
                } else if self.bits >= 32 {
                    u32::MAX
                } else {
                    u32::MAX << (32 - self.bits)
                };
                IpAddr::V4((n & mask).into())
            }
            IpAddr::V6(v6) => {
                let n = u128::from(v6);
                let mask = if self.bits == 0 {
                    0
                } else if self.bits >= 128 {
                    u128::MAX
                } else {
                    u128::MAX << (128 - self.bits)
                };
                IpAddr::V6((n & mask).into())
            }
        };
        Self {
            addr,
            bits: self.bits,
        }
    }

    pub fn contains(&self, addr: IpAddr) -> bool {
        match (self.addr, addr) {
            (IpAddr::V4(net), IpAddr::V4(ip)) => {
                mask_u32(u32::from(net), self.bits) == mask_u32(u32::from(ip), self.bits)
            }
            (IpAddr::V6(net), IpAddr::V6(ip)) => {
                mask_u128(u128::from(net), self.bits) == mask_u128(u128::from(ip), self.bits)
            }
            _ => false,
        }
    }
}

fn mask_u32(value: u32, bits: u8) -> u32 {
    if bits == 0 {
        0
    } else if bits >= 32 {
        value
    } else {
        value & (u32::MAX << (32 - bits))
    }
}

fn mask_u128(value: u128, bits: u8) -> u128 {
    if bits == 0 {
        0
    } else if bits >= 128 {
        value
    } else {
        value & (u128::MAX << (128 - bits))
    }
}

impl fmt::Display for IpPrefix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.addr, self.bits)
    }
}

impl Serialize for IpPrefix {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for IpPrefix {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        IpPrefix::parse(&text).map_err(D::Error::custom)
    }
}

fn is_zero_u16(value: &u16) -> bool {
    *value == 0
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<IpPrefix>,
    #[serde(default, skip_serializing_if = "is_zero_u16")]
    pub port_from: u16,
    #[serde(default, skip_serializing_if = "is_zero_u16")]
    pub port_to: u16,
    pub line: String,
}

impl Place {
    pub fn has_ports(&self) -> bool {
        self.port_from != 0
    }

    pub fn port_width(&self) -> i32 {
        if !self.has_ports() {
            1 << 16
        } else {
            self.port_to as i32 - self.port_from as i32
        }
    }

    pub fn ports(&self, port: u16) -> bool {
        !self.has_ports() || (port >= self.port_from && port <= self.port_to)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Destination {
    pub addr_port: Option<(IpAddr, u16)>,
    pub name: String,
}

#[derive(Debug, Clone, Default)]
pub struct Places {
    addresses: Vec<Place>,
    names: HashMap<String, Vec<Place>>,
    ranges: Vec<Place>,
    anywhere: Vec<Place>,
}

impl Places {
    pub fn has_names(&self) -> bool {
        !self.names.is_empty()
    }

    pub fn match_destination(&self, to: &Destination) -> Option<&Place> {
        let (addr, port) = match to.addr_port {
            Some((addr, port)) => (Some(unmap(addr)), port),
            None => (None, 0),
        };
        if let Some(addr) = addr
            && let Some(place) = first_prefix(&self.addresses, addr, port)
        {
            return Some(place);
        }
        let mut name = to.name.as_str();
        while !name.is_empty() {
            if let Some(list) = self.names.get(name)
                && let Some(place) = first_port(list, port)
            {
                return Some(place);
            }
            name = parent_name(name);
        }
        if let Some(addr) = addr
            && let Some(place) = first_prefix(&self.ranges, addr, port)
        {
            return Some(place);
        }
        first_port(&self.anywhere, port)
    }
}

fn unmap(addr: IpAddr) -> IpAddr {
    match addr {
        IpAddr::V6(v6) => {
            let octets = v6.octets();
            if octets[..10].iter().all(|b| *b == 0) && octets[10] == 0xff && octets[11] == 0xff {
                IpAddr::V4([octets[12], octets[13], octets[14], octets[15]].into())
            } else {
                IpAddr::V6(v6)
            }
        }
        other => other,
    }
}

fn first_prefix(list: &[Place], addr: IpAddr, port: u16) -> Option<&Place> {
    list.iter()
        .find(|place| place.prefix.is_some_and(|prefix| prefix.contains(addr)) && place.ports(port))
}

fn first_port(list: &[Place], port: u16) -> Option<&Place> {
    list.iter().find(|place| place.ports(port))
}

fn parent_name(name: &str) -> &str {
    match name.find('.') {
        Some(index) => &name[index + 1..],
        None => "",
    }
}

fn by_ports(a: &Place, b: &Place) -> Ordering {
    if a.has_ports() != b.has_ports() {
        return if a.has_ports() {
            Ordering::Less
        } else {
            Ordering::Greater
        };
    }
    a.port_width().cmp(&b.port_width())
}

/// Returns the cleaned host name, or None when a place cannot use it.
pub fn clean_name(text: &str) -> Option<String> {
    let text = text.strip_suffix('.').unwrap_or(text);
    if text.is_empty() || text.len() > 253 || IpAddr::from_str(text).is_ok() {
        return None;
    }
    let mut out = Vec::with_capacity(text.len());
    let mut label = 0usize;
    for &byte in text.as_bytes() {
        let c = match byte {
            b'A'..=b'Z' => byte + (b'a' - b'A'),
            b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' => byte,
            b'.' => {
                if label == 0 {
                    return None;
                }
                label = 0;
                out.push(byte);
                continue;
            }
            _ => return None,
        };
        label += 1;
        if label > 63 {
            return None;
        }
        out.push(c);
    }
    if label == 0 {
        return None;
    }
    String::from_utf8(out).ok()
}

pub fn check_place(place: &Place, lines: &HashSet<String>) -> Result<(), DomainError> {
    if !lines.contains(&place.line) {
        return Err(DomainError::new("place on an unknown line"));
    }
    if (place.port_from == 0 && place.port_to != 0) || place.port_from > place.port_to {
        return Err(DomainError::new("invalid place ports"));
    }
    if !place.name.is_empty() {
        let valid_name = clean_name(&place.name).is_some_and(|clean| clean == place.name);
        if !valid_name || place.prefix.is_some() {
            return Err(DomainError::new("invalid place name"));
        }
        return Ok(());
    }
    if let Some(prefix) = place.prefix {
        if prefix.masked() != prefix || prefix.is4in6() {
            return Err(DomainError::new("invalid place address"));
        }
        return Ok(());
    }
    if !place.has_ports() {
        return Err(DomainError::new("empty place"));
    }
    Ok(())
}

pub fn compile_places(
    by_app: &BTreeMap<String, Vec<Place>>,
    lines: &HashSet<String>,
) -> Result<(HashMap<String, Places>, bool), DomainError> {
    if by_app.is_empty() {
        return Ok((HashMap::new(), false));
    }
    let mut total = 0usize;
    let mut named = false;
    let mut out = HashMap::with_capacity(by_app.len());
    for (app, list) in by_app {
        if app.is_empty() || app.len() > 512 || list.is_empty() || list.len() > MAX_PLACES_PER_APP {
            return Err(DomainError::new("invalid app places"));
        }
        total += list.len();
        if total > MAX_PLACES {
            return Err(DomainError::new("too many places"));
        }
        let mut compiled = Places::default();
        let mut seen: HashSet<Place> = HashSet::new();
        for place in list {
            check_place(place, lines)?;
            let mut key = place.clone();
            key.line.clear();
            if !seen.insert(key) {
                return Err(DomainError::new("duplicate place"));
            }
            if !place.name.is_empty() {
                compiled
                    .names
                    .entry(place.name.clone())
                    .or_default()
                    .push(place.clone());
                named = true;
            } else if place.prefix.is_some_and(|prefix| prefix.is_single_ip()) {
                compiled.addresses.push(place.clone());
            } else if place.prefix.is_some() {
                compiled.ranges.push(place.clone());
            } else {
                compiled.anywhere.push(place.clone());
            }
        }
        compiled.addresses.sort_by(by_ports);
        for places in compiled.names.values_mut() {
            places.sort_by(by_ports);
        }
        compiled.ranges.sort_by(|a, b| {
            let a_bits = a.prefix.map(|p| p.bits).unwrap_or(0);
            let b_bits = b.prefix.map(|p| p.bits).unwrap_or(0);
            let width = b_bits.cmp(&a_bits);
            if width != Ordering::Equal {
                width
            } else {
                by_ports(a, b)
            }
        });
        compiled.anywhere.sort_by(by_ports);
        out.insert(app.clone(), compiled);
    }
    Ok((out, named))
}
