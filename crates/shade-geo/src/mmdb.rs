//! Pure-Rust MaxMind DB (MMDB) v2 binary reader.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

const METADATA_MARKER: &[u8] = b"\xab\xcd\xefMaxMind.com";
const METADATA_SEARCH_WINDOW: usize = 128 * 1024;
const DATA_SECTION_SEPARATOR_LEN: usize = 16;
const MAX_DECODE_DEPTH: usize = 32;

#[derive(Debug, Clone, PartialEq)]
pub enum MmdbError {
    InvalidDatabase(String),
    UnsupportedFormat(String),
}

impl std::fmt::Display for MmdbError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidDatabase(msg) => write!(f, "invalid MMDB database: {msg}"),
            Self::UnsupportedFormat(msg) => write!(f, "unsupported MMDB format: {msg}"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Metadata {
    pub node_count: u32,
    pub record_size: u16,
    pub ip_version: u16,
    pub database_type: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RawGeoRecord {
    pub country_code: Option<String>,
    pub city: Option<String>,
    pub subdivision_code: Option<String>,
    pub timezone: Option<String>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
}

#[derive(Debug, Clone)]
enum DataValue {
    Utf8String(String),
    Double(f64),
    Float(f32),
    Bytes(Vec<u8>),
    Uint(u128),
    Int32(i32),
    Bool(bool),
    Map(HashMap<String, DataValue>),
    Array(Vec<DataValue>),
}

impl DataValue {
    fn as_str(&self) -> Option<&str> {
        match self {
            Self::Utf8String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    fn as_map(&self) -> Option<&HashMap<String, DataValue>> {
        match self {
            Self::Map(m) => Some(m),
            _ => None,
        }
    }

    fn as_array(&self) -> Option<&[DataValue]> {
        match self {
            Self::Array(a) => Some(a.as_slice()),
            _ => None,
        }
    }

    fn as_u64(&self) -> Option<u64> {
        match self {
            Self::Uint(v) => u64::try_from(*v).ok(),
            _ => None,
        }
    }

    fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Double(v) => Some(*v),
            Self::Float(v) => Some(*v as f64),
            _ => None,
        }
    }
}

/// Parsed MaxMind DB v2 reader holding raw MMDB bytes in memory.
pub struct MmdbReader {
    data: Vec<u8>,
    metadata: Metadata,
    node_byte_size: usize,
    search_tree_size: usize,
    data_section_start: usize,
    data_section_end: usize,
}

impl MmdbReader {
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, MmdbError> {
        let marker_pos = find_metadata_marker(&bytes).ok_or_else(|| {
            MmdbError::InvalidDatabase("metadata marker not found".to_string())
        })?;
        let meta_start = marker_pos + METADATA_MARKER.len();
        let meta_slice = bytes.get(meta_start..).ok_or_else(|| {
            MmdbError::InvalidDatabase("truncated metadata section".to_string())
        })?;

        let (meta_val, _) = decode_value(meta_slice, 0, 0)?;
        let meta_map = meta_val
            .as_map()
            .ok_or_else(|| MmdbError::InvalidDatabase("metadata is not a map".to_string()))?;

        let node_count = meta_map
            .get("node_count")
            .and_then(DataValue::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .ok_or_else(|| MmdbError::InvalidDatabase("missing node_count".to_string()))?;

        let record_size = meta_map
            .get("record_size")
            .and_then(DataValue::as_u64)
            .and_then(|v| u16::try_from(v).ok())
            .ok_or_else(|| MmdbError::InvalidDatabase("missing record_size".to_string()))?;

        if !matches!(record_size, 24 | 28 | 32) {
            return Err(MmdbError::UnsupportedFormat(format!(
                "record_size={record_size} (expected 24, 28, or 32)"
            )));
        }

        let ip_version = meta_map
            .get("ip_version")
            .and_then(DataValue::as_u64)
            .and_then(|v| u16::try_from(v).ok())
            .ok_or_else(|| MmdbError::InvalidDatabase("missing ip_version".to_string()))?;

        if !matches!(ip_version, 4 | 6) {
            return Err(MmdbError::UnsupportedFormat(format!(
                "ip_version={ip_version} (expected 4 or 6)"
            )));
        }

        let database_type = meta_map
            .get("database_type")
            .and_then(DataValue::as_str)
            .unwrap_or("unknown")
            .to_string();

        let node_byte_size = (record_size as usize * 2) / 8;
        let search_tree_size = (node_count as usize)
            .checked_mul(node_byte_size)
            .ok_or_else(|| MmdbError::InvalidDatabase("search tree size overflow".to_string()))?;
        let data_section_start = search_tree_size
            .checked_add(DATA_SECTION_SEPARATOR_LEN)
            .ok_or_else(|| MmdbError::InvalidDatabase("data section offset overflow".to_string()))?;

        if data_section_start > marker_pos {
            return Err(MmdbError::InvalidDatabase(
                "search tree overlaps metadata marker".to_string(),
            ));
        }

        Ok(Self {
            data: bytes,
            metadata: Metadata {
                node_count,
                record_size,
                ip_version,
                database_type,
            },
            node_byte_size,
            search_tree_size,
            data_section_start,
            data_section_end: marker_pos,
        })
    }

    pub fn database_type(&self) -> &str {
        &self.metadata.database_type
    }

    pub fn lookup_raw(&self, ip: IpAddr) -> Result<Option<RawGeoRecord>, MmdbError> {
        let offset = match (ip, self.metadata.ip_version) {
            (IpAddr::V4(v4), 4) => self.find_address_in_tree(&v4.octets())?,
            (IpAddr::V4(v4), 6) => {
                let mut mapped = [0u8; 16];
                mapped[12..16].copy_from_slice(&v4.octets());
                match self.find_address_in_tree(&mapped)? {
                    Some(off) => Some(off),
                    None => {
                        let v4_mapped = v4.to_ipv6_mapped().octets();
                        self.find_address_in_tree(&v4_mapped)?
                    }
                }
            }
            (IpAddr::V6(v6), 6) => self.find_address_in_tree(&v6.octets())?,
            (IpAddr::V6(_), 4) => None,
            _ => None,
        };

        let Some(data_pointer) = offset else {
            return Ok(None);
        };

        let data_slice = &self.data[self.data_section_start..self.data_section_end];
        let (value, _) = decode_value(data_slice, data_pointer, 0)?;
        Ok(Some(extract_geo_record(&value)))
    }

    fn find_address_in_tree(&self, addr_bytes: &[u8]) -> Result<Option<usize>, MmdbError> {
        let mut node: u32 = 0;
        let bit_count = addr_bytes.len() * 8;
        let node_count = self.metadata.node_count;

        for i in 0..bit_count {
            if node >= node_count {
                break;
            }
            let byte = addr_bytes[i / 8];
            let bit = (byte >> (7 - (i % 8))) & 1;
            node = self.read_node(node, bit)?;
        }

        if node == node_count {
            Ok(None)
        } else if node > node_count {
            let resolved = (node - node_count) as usize;
            if resolved < DATA_SECTION_SEPARATOR_LEN {
                return Err(MmdbError::InvalidDatabase(
                    "invalid data pointer into separator".to_string(),
                ));
            }
            let rel_offset = resolved - DATA_SECTION_SEPARATOR_LEN;
            if self.data_section_start + rel_offset >= self.data_section_end {
                return Err(MmdbError::InvalidDatabase(
                    "data pointer out of bounds".to_string(),
                ));
            }
            Ok(Some(rel_offset))
        } else {
            Ok(None)
        }
    }

    fn read_node(&self, node_num: u32, side: u8) -> Result<u32, MmdbError> {
        let offset = (node_num as usize)
            .checked_mul(self.node_byte_size)
            .ok_or_else(|| MmdbError::InvalidDatabase("node offset overflow".to_string()))?;
        if offset + self.node_byte_size > self.search_tree_size {
            return Err(MmdbError::InvalidDatabase("node index out of bounds".to_string()));
        }
        let b = &self.data[offset..offset + self.node_byte_size];
        let val = match (self.metadata.record_size, side) {
            (24, 0) => u32::from_be_bytes([0, b[0], b[1], b[2]]),
            (24, _) => u32::from_be_bytes([0, b[3], b[4], b[5]]),
            (28, 0) => u32::from_be_bytes([(b[3] >> 4) & 0x0f, b[0], b[1], b[2]]),
            (28, _) => u32::from_be_bytes([b[3] & 0x0f, b[4], b[5], b[6]]),
            (32, 0) => u32::from_be_bytes([b[0], b[1], b[2], b[3]]),
            (32, _) => u32::from_be_bytes([b[4], b[5], b[6], b[7]]),
            _ => return Err(MmdbError::UnsupportedFormat("invalid record_size".to_string())),
        };
        Ok(val)
    }
}

fn find_metadata_marker(bytes: &[u8]) -> Option<usize> {
    let start = bytes.len().saturating_sub(METADATA_SEARCH_WINDOW);
    let hay = &bytes[start..];
    if hay.len() < METADATA_MARKER.len() {
        return None;
    }
    let last_possible = hay.len() - METADATA_MARKER.len();
    for i in (0..=last_possible).rev() {
        if &hay[i..i + METADATA_MARKER.len()] == METADATA_MARKER {
            return Some(start + i);
        }
    }
    None
}

fn decode_value(data: &[u8], offset: usize, depth: usize) -> Result<(DataValue, usize), MmdbError> {
    if depth > MAX_DECODE_DEPTH {
        return Err(MmdbError::InvalidDatabase("max decode depth exceeded".to_string()));
    }
    let ctrl = *data
        .get(offset)
        .ok_or_else(|| MmdbError::InvalidDatabase("unexpected EOF reading control byte".to_string()))?;
    let mut cursor = offset + 1;
    let raw_type = ctrl >> 5;

    // Type 1: Pointer
    if raw_type == 1 {
        let pointer_size = ((ctrl >> 3) & 0x03) as usize;
        let base_bits = (ctrl & 0x07) as usize;
        let target = match pointer_size {
            0 => {
                let b0 = *data.get(cursor).ok_or_else(eof_err)? as usize;
                cursor += 1;
                (base_bits << 8) + b0
            }
            1 => {
                let b0 = *data.get(cursor).ok_or_else(eof_err)? as usize;
                let b1 = *data.get(cursor + 1).ok_or_else(eof_err)? as usize;
                cursor += 2;
                (base_bits << 16) + (b0 << 8) + b1 + 2048
            }
            2 => {
                let b0 = *data.get(cursor).ok_or_else(eof_err)? as usize;
                let b1 = *data.get(cursor + 1).ok_or_else(eof_err)? as usize;
                let b2 = *data.get(cursor + 2).ok_or_else(eof_err)? as usize;
                cursor += 3;
                (base_bits << 24) + (b0 << 16) + (b1 << 8) + b2 + 526_336
            }
            _ => {
                let bytes = read_slice(data, cursor, 4)?;
                cursor += 4;
                u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize
            }
        };
        let (val, _) = decode_value(data, target, depth + 1)?;
        return Ok((val, cursor));
    }

    let data_type = if raw_type == 0 {
        let ext = *data.get(cursor).ok_or_else(eof_err)?;
        cursor += 1;
        ext + 7
    } else {
        raw_type
    };

    let size_ctrl = (ctrl & 0x1f) as usize;
    let size = if data_type == 14 {
        // Boolean encodes value directly in size control bits.
        return Ok((DataValue::Bool(size_ctrl != 0), cursor));
    } else if size_ctrl < 29 {
        size_ctrl
    } else if size_ctrl == 29 {
        let b0 = *data.get(cursor).ok_or_else(eof_err)? as usize;
        cursor += 1;
        29 + b0
    } else if size_ctrl == 30 {
        let bytes = read_slice(data, cursor, 2)?;
        cursor += 2;
        285 + ((bytes[0] as usize) << 8) + bytes[1] as usize
    } else {
        let bytes = read_slice(data, cursor, 3)?;
        cursor += 3;
        65_821 + ((bytes[0] as usize) << 16) + ((bytes[1] as usize) << 8) + bytes[2] as usize
    };

    match data_type {
        2 => {
            let bytes = read_slice(data, cursor, size)?;
            let s = std::str::from_utf8(bytes)
                .map_err(|_| MmdbError::InvalidDatabase("invalid UTF-8 string".to_string()))?;
            Ok((DataValue::Utf8String(s.to_string()), cursor + size))
        }
        3 => {
            if size != 8 {
                return Err(MmdbError::InvalidDatabase("invalid double size".to_string()));
            }
            let b = read_slice(data, cursor, 8)?;
            let v = f64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
            Ok((DataValue::Double(v), cursor + 8))
        }
        4 => {
            let b = read_slice(data, cursor, size)?;
            Ok((DataValue::Bytes(b.to_vec()), cursor + size))
        }
        5 | 6 | 9 | 10 => {
            let b = read_slice(data, cursor, size)?;
            let mut val: u128 = 0;
            for byte in b {
                val = (val << 8) | (*byte as u128);
            }
            Ok((DataValue::Uint(val), cursor + size))
        }
        7 => {
            let mut map = HashMap::with_capacity(size.min(64));
            for _ in 0..size {
                let (k, next) = decode_value(data, cursor, depth + 1)?;
                cursor = next;
                let (v, next) = decode_value(data, cursor, depth + 1)?;
                cursor = next;
                if let Some(key) = k.as_str() {
                    map.insert(key.to_string(), v);
                }
            }
            Ok((DataValue::Map(map), cursor))
        }
        8 => {
            let b = read_slice(data, cursor, size)?;
            let mut val: i32 = 0;
            for byte in b {
                val = (val << 8) | (*byte as i32);
            }
            Ok((DataValue::Int32(val), cursor + size))
        }
        11 => {
            let mut arr = Vec::with_capacity(size.min(64));
            for _ in 0..size {
                let (v, next) = decode_value(data, cursor, depth + 1)?;
                cursor = next;
                arr.push(v);
            }
            Ok((DataValue::Array(arr), cursor))
        }
        12 | 13 => Ok((DataValue::Bool(false), cursor)),
        15 => {
            if size != 4 {
                return Err(MmdbError::InvalidDatabase("invalid float size".to_string()));
            }
            let b = read_slice(data, cursor, 4)?;
            let v = f32::from_be_bytes([b[0], b[1], b[2], b[3]]);
            Ok((DataValue::Float(v), cursor + 4))
        }
        other => Err(MmdbError::InvalidDatabase(format!(
            "unknown MMDB data type {other}"
        ))),
    }
}

fn read_slice(data: &[u8], start: usize, len: usize) -> Result<&[u8], MmdbError> {
    let end = start
        .checked_add(len)
        .ok_or_else(|| MmdbError::InvalidDatabase("slice length overflow".to_string()))?;
    data.get(start..end).ok_or_else(eof_err)
}

fn eof_err() -> MmdbError {
    MmdbError::InvalidDatabase("unexpected EOF in MMDB data section".to_string())
}

fn extract_geo_record(value: &DataValue) -> RawGeoRecord {
    let root = value.as_map();

    let country_code = root
        .and_then(|m| m.get("country"))
        .and_then(DataValue::as_map)
        .and_then(|c| c.get("iso_code"))
        .and_then(DataValue::as_str)
        .map(ToOwned::to_owned);

    let city = root
        .and_then(|m| m.get("city"))
        .and_then(DataValue::as_map)
        .and_then(|c| c.get("names"))
        .and_then(DataValue::as_map)
        .and_then(|n| n.get("en"))
        .and_then(DataValue::as_str)
        .map(ToOwned::to_owned);

    let subdivision_code = root
        .and_then(|m| m.get("subdivisions"))
        .and_then(DataValue::as_array)
        .and_then(|a| a.first())
        .and_then(DataValue::as_map)
        .and_then(|s| s.get("iso_code"))
        .and_then(DataValue::as_str)
        .map(ToOwned::to_owned);

    let location = root
        .and_then(|m| m.get("location"))
        .and_then(DataValue::as_map);

    let timezone = location
        .and_then(|l| l.get("time_zone"))
        .and_then(DataValue::as_str)
        .map(ToOwned::to_owned);

    let latitude = location.and_then(|l| l.get("latitude")).and_then(DataValue::as_f64);
    let longitude = location.and_then(|l| l.get("longitude")).and_then(DataValue::as_f64);

    RawGeoRecord {
        country_code,
        city,
        subdivision_code,
        timezone,
        latitude,
        longitude,
    }
}

#[cfg(test)]
pub(crate) fn encode_str(s: &str) -> Vec<u8> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() + 4);
    if bytes.len() < 29 {
        out.push((2 << 5) | (bytes.len() as u8));
    } else {
        out.push((2 << 5) | 29);
        out.push((bytes.len() - 29) as u8);
    }
    out.extend_from_slice(bytes);
    out
}

#[cfg(test)]
fn encode_u16(v: u16) -> Vec<u8> {
    let mut out = vec![(5 << 5) | 2];
    out.extend_from_slice(&v.to_be_bytes());
    out
}

#[cfg(test)]
fn encode_u32(v: u32) -> Vec<u8> {
    let mut out = vec![(6 << 5) | 4];
    out.extend_from_slice(&v.to_be_bytes());
    out
}

#[cfg(test)]
fn encode_double(v: f64) -> Vec<u8> {
    let mut out = vec![(3 << 5) | 8];
    out.extend_from_slice(&v.to_be_bytes());
    out
}

#[cfg(test)]
fn encode_map(entries: Vec<(&str, Vec<u8>)>) -> Vec<u8> {
    let mut out = vec![(7 << 5) | (entries.len() as u8)];
    for (k, v) in entries {
        out.extend_from_slice(&encode_str(k));
        out.extend_from_slice(&v);
    }
    out
}

#[cfg(test)]
fn build_single_ip_mmdb(
    ip_version: u16,
    record_size: u16,
    addr_bits: &[u8],
    data_section: Vec<u8>,
) -> Vec<u8> {
    let bit_count = addr_bits.len() * 8;
    let node_count = bit_count as u32;
    let data_record = node_count + (DATA_SECTION_SEPARATOR_LEN as u32);
    let mut tree = Vec::new();

    for i in 0..bit_count {
        let bit = (addr_bits[i / 8] >> (7 - (i % 8))) & 1;
        let next = if i + 1 == bit_count {
            data_record
        } else {
            (i + 1) as u32
        };
        let (left, right) = if bit == 0 {
            (next, node_count)
        } else {
            (node_count, next)
        };
        match record_size {
            24 => {
                tree.extend_from_slice(&left.to_be_bytes()[1..4]);
                tree.extend_from_slice(&right.to_be_bytes()[1..4]);
            }
            28 => {
                let lb = left.to_be_bytes();
                let rb = right.to_be_bytes();
                tree.extend_from_slice(&lb[1..4]);
                tree.push(((lb[0] & 0x0f) << 4) | (rb[0] & 0x0f));
                tree.extend_from_slice(&rb[1..4]);
            }
            _ => {
                tree.extend_from_slice(&left.to_be_bytes());
                tree.extend_from_slice(&right.to_be_bytes());
            }
        }
    }

    let metadata = encode_map(vec![
        ("node_count", encode_u32(node_count)),
        ("record_size", encode_u16(record_size)),
        ("ip_version", encode_u16(ip_version)),
        ("database_type", encode_str("SHADE-Test-City")),
    ]);

    let mut out = Vec::new();
    out.extend_from_slice(&tree);
    out.extend_from_slice(&[0u8; DATA_SECTION_SEPARATOR_LEN]);
    out.extend_from_slice(&data_section);
    out.extend_from_slice(METADATA_MARKER);
    out.extend_from_slice(&metadata);
    out
}

#[cfg(test)]
pub(crate) fn build_sample_ipv4_mmdb(ip: Ipv4Addr) -> Vec<u8> {
    build_single_ip_mmdb(4, 24, &ip.octets(), tests::sample_city_data())
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn sample_city_data() -> Vec<u8> {
        let country = encode_map(vec![("iso_code", encode_str("DE"))]);
        let names = encode_map(vec![("en", encode_str("Frankfurt"))]);
        let city = encode_map(vec![("names", names)]);
        let location = encode_map(vec![
            ("time_zone", encode_str("Europe/Berlin")),
            ("latitude", encode_double(50.1109)),
            ("longitude", encode_double(8.6821)),
        ]);
        encode_map(vec![
            ("country", country),
            ("city", city),
            ("location", location),
        ])
    }

    #[test]
    fn reads_24bit_ipv4_mmdb() {
        let ip = Ipv4Addr::new(185, 10, 20, 30);
        let bytes = build_single_ip_mmdb(4, 24, &ip.octets(), sample_city_data());
        let reader = MmdbReader::from_bytes(bytes).expect("valid mmdb");
        assert_eq!(reader.database_type(), "SHADE-Test-City");

        let rec = reader
            .lookup_raw(IpAddr::V4(ip))
            .expect("lookup ok")
            .expect("record found");
        assert_eq!(rec.country_code.as_deref(), Some("DE"));
        assert_eq!(rec.city.as_deref(), Some("Frankfurt"));
        assert_eq!(rec.timezone.as_deref(), Some("Europe/Berlin"));
        assert_eq!(rec.latitude, Some(50.1109));
        assert_eq!(rec.longitude, Some(8.6821));

        let missing = reader
            .lookup_raw(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1)))
            .expect("lookup ok");
        assert!(missing.is_none());
    }

    #[test]
    fn reads_28bit_ipv6_mmdb_for_ipv4_lookup() {
        let ip = Ipv4Addr::new(93, 184, 216, 34);
        let mut v6_bytes = [0u8; 16];
        v6_bytes[12..16].copy_from_slice(&ip.octets());
        let bytes = build_single_ip_mmdb(6, 28, &v6_bytes, sample_city_data());
        let reader = MmdbReader::from_bytes(bytes).expect("valid ipv6 mmdb");

        let rec = reader
            .lookup_raw(IpAddr::V4(ip))
            .expect("lookup ok")
            .expect("record found");
        assert_eq!(rec.country_code.as_deref(), Some("DE"));

        let v6_miss = reader
            .lookup_raw(IpAddr::V6(Ipv6Addr::new(0x2606, 0x4700, 0, 0, 0, 0, 0, 0x1111)))
            .expect("lookup ok");
        assert!(v6_miss.is_none());
    }

    #[test]
    fn rejects_invalid_mmdb() {
        assert!(MmdbReader::from_bytes(b"not an mmdb".to_vec()).is_err());
    }
}
