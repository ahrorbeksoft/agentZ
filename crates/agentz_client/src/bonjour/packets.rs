//! DNS messages as mDNS sends them (RFC 1035, 6762 and 6763), as much as `_agentz._tcp`
//! needs: questions, and PTR, SRV, TXT and A records, with names read through compression.
//! Names are written whole, which every reader takes.

use std::net::{Ipv4Addr, SocketAddr};

use anyhow::{Result, bail, ensure};

use super::{Announcement, FoundServer, SERVICE_TYPE};

pub const TYPE_A: u16 = 1;
pub const TYPE_PTR: u16 = 12;
pub const TYPE_TXT: u16 = 16;
pub const TYPE_SRV: u16 = 33;
pub const TYPE_ANY: u16 = 255;
const CLASS_IN: u16 = 1;
/// A question's class with this bit asks for a unicast answer; a record's says it replaces
/// what's cached.
const TOP_BIT: u16 = 0x8000;
/// The flags of an authoritative answer.
const RESPONSE_FLAGS: u16 = 0x8400;
/// How long the records hold: RFC 6762's for host records and the rest.
pub const HOST_TTL: u32 = 120;
pub const SERVICE_TTL: u32 = 4500;

/// The service's name in the `.local` domain.
pub fn service_name() -> String {
    format!("{SERVICE_TYPE}.local")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub name: String,
    pub kind: u16,
    /// It asks for a unicast answer (the QU bit).
    pub unicast: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordData {
    Ptr(String),
    Srv { port: u16, target: String },
    Txt(Vec<u8>),
    A(Ipv4Addr),
    Other(u16),
}

impl RecordData {
    fn kind(&self) -> u16 {
        match self {
            RecordData::Ptr(_) => TYPE_PTR,
            RecordData::Srv { .. } => TYPE_SRV,
            RecordData::Txt(_) => TYPE_TXT,
            RecordData::A(_) => TYPE_A,
            RecordData::Other(kind) => *kind,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub name: String,
    pub data: RecordData,
    pub ttl: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Message {
    pub id: u16,
    pub is_response: bool,
    pub questions: Vec<Question>,
    /// Answers, authorities and additionals together.
    pub records: Vec<Record>,
}

impl Message {
    pub fn query(id: u16, questions: Vec<Question>) -> Self {
        Self {
            id,
            is_response: false,
            questions,
            records: Vec::new(),
        }
    }

    /// The message's bytes; a response's records all go in its answers.
    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(512);
        bytes.extend(self.id.to_be_bytes());
        let flags: u16 = if self.is_response { RESPONSE_FLAGS } else { 0 };
        bytes.extend(flags.to_be_bytes());
        bytes.extend((self.questions.len() as u16).to_be_bytes());
        bytes.extend((self.records.len() as u16).to_be_bytes());
        bytes.extend(0u16.to_be_bytes());
        bytes.extend(0u16.to_be_bytes());
        for question in &self.questions {
            write_name(&mut bytes, &question.name);
            bytes.extend(question.kind.to_be_bytes());
            let class = if question.unicast {
                CLASS_IN | TOP_BIT
            } else {
                CLASS_IN
            };
            bytes.extend(class.to_be_bytes());
        }
        for record in &self.records {
            write_name(&mut bytes, &record.name);
            bytes.extend(record.data.kind().to_be_bytes());
            // PTRs are shared among responders; the rest are this host's alone.
            let class = match record.data {
                RecordData::Ptr(_) => CLASS_IN,
                _ => CLASS_IN | TOP_BIT,
            };
            bytes.extend(class.to_be_bytes());
            bytes.extend(record.ttl.to_be_bytes());
            let mut data = Vec::new();
            match &record.data {
                RecordData::Ptr(name) => write_name(&mut data, name),
                RecordData::Srv { port, target } => {
                    data.extend(0u16.to_be_bytes());
                    data.extend(0u16.to_be_bytes());
                    data.extend(port.to_be_bytes());
                    write_name(&mut data, target);
                }
                RecordData::Txt(txt) => data.extend(txt),
                RecordData::A(address) => data.extend(address.octets()),
                RecordData::Other(_) => {}
            }
            bytes.extend((data.len() as u16).to_be_bytes());
            bytes.extend(data);
        }
        bytes
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut reader = Reader { bytes, position: 0 };
        let id = reader.u16()?;
        let flags = reader.u16()?;
        let question_count = reader.u16()?;
        let record_count =
            u32::from(reader.u16()?) + u32::from(reader.u16()?) + u32::from(reader.u16()?);
        let mut message = Message {
            id,
            is_response: flags & TOP_BIT != 0,
            ..Message::default()
        };
        for _ in 0..question_count {
            let name = reader.name()?;
            let kind = reader.u16()?;
            let class = reader.u16()?;
            message.questions.push(Question {
                name,
                kind,
                unicast: class & TOP_BIT != 0,
            });
        }
        for _ in 0..record_count {
            let name = reader.name()?;
            let kind = reader.u16()?;
            let _class = reader.u16()?;
            let ttl = reader.u32()?;
            let length = usize::from(reader.u16()?);
            let end = reader.position + length;
            ensure!(end <= bytes.len(), "a record past the message's end");
            let data = match kind {
                TYPE_PTR => RecordData::Ptr(reader.name()?),
                TYPE_SRV => {
                    let _priority = reader.u16()?;
                    let _weight = reader.u16()?;
                    let port = reader.u16()?;
                    RecordData::Srv {
                        port,
                        target: reader.name()?,
                    }
                }
                TYPE_TXT => RecordData::Txt(bytes[reader.position..end].to_vec()),
                TYPE_A if length == 4 => {
                    let octets = &bytes[reader.position..end];
                    RecordData::A(Ipv4Addr::new(octets[0], octets[1], octets[2], octets[3]))
                }
                other => RecordData::Other(other),
            };
            reader.position = end;
            message.records.push(Record { name, data, ttl });
        }
        Ok(message)
    }
}

fn write_name(bytes: &mut Vec<u8>, name: &str) {
    for label in name.trim_end_matches('.').split('.') {
        let label = &label.as_bytes()[..label.len().min(63)];
        bytes.push(label.len() as u8);
        bytes.extend(label);
    }
    bytes.push(0);
}

struct Reader<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl Reader<'_> {
    fn u16(&mut self) -> Result<u16> {
        let Some(bytes) = self.bytes.get(self.position..self.position + 2) else {
            bail!("a message cut short");
        };
        self.position += 2;
        Ok(u16::from_be_bytes([bytes[0], bytes[1]]))
    }

    fn u32(&mut self) -> Result<u32> {
        Ok((u32::from(self.u16()?) << 16) | u32::from(self.u16()?))
    }

    /// A name, following compression pointers, at most as many as the message has bytes.
    fn name(&mut self) -> Result<String> {
        let mut labels: Vec<String> = Vec::new();
        let mut position = self.position;
        let mut jumped = false;
        for _ in 0..self.bytes.len() {
            let Some(&length) = self.bytes.get(position) else {
                bail!("a name past the message's end");
            };
            if length & 0xc0 == 0xc0 {
                let Some(&low) = self.bytes.get(position + 1) else {
                    bail!("a name past the message's end");
                };
                if !jumped {
                    self.position = position + 2;
                    jumped = true;
                }
                position = (usize::from(length & 0x3f) << 8) | usize::from(low);
                continue;
            }
            if length == 0 {
                if !jumped {
                    self.position = position + 1;
                }
                return Ok(labels.join("."));
            }
            let start = position + 1;
            let end = start + usize::from(length);
            let Some(label) = self.bytes.get(start..end) else {
                bail!("a name past the message's end");
            };
            labels.push(String::from_utf8_lossy(label).into_owned());
            position = end;
        }
        bail!("a name that loops")
    }
}

/// A TXT record's strings, each a length and `key=value`.
pub fn txt_record(entries: &[(&str, &str)]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for (key, value) in entries {
        let entry = format!("{key}={value}");
        let entry = &entry.as_bytes()[..entry.len().min(255)];
        bytes.push(entry.len() as u8);
        bytes.extend(entry);
    }
    bytes
}

/// A TXT record's `key=value` strings; a key alone has an empty value.
pub fn read_txt(txt: &[u8]) -> Vec<(String, String)> {
    let mut entries = Vec::new();
    let mut position = 0;
    while let Some(&length) = txt.get(position) {
        let start = position + 1;
        let end = (start + usize::from(length)).min(txt.len());
        let entry = String::from_utf8_lossy(&txt[start..end]);
        let (key, value) = entry.split_once('=').unwrap_or((&entry, ""));
        if !key.is_empty() {
            entries.push((key.to_string(), value.to_string()));
        }
        position = end;
    }
    entries
}

/// What a server announces: the service's PTR, then its SRV, TXT and host's A records.
/// A `ttl` of 0 says goodbye.
pub fn announcement_records(announcement: &Announcement, ttl: Option<u32>) -> Vec<Record> {
    let instance = format!("{}.{}", announcement.instance(), service_name());
    let host = format!("{}.local", announcement.instance());
    let mut records = vec![
        Record {
            name: service_name(),
            data: RecordData::Ptr(instance.clone()),
            ttl: ttl.unwrap_or(SERVICE_TTL),
        },
        Record {
            name: instance.clone(),
            data: RecordData::Srv {
                port: announcement.port,
                target: host.clone(),
            },
            ttl: ttl.unwrap_or(HOST_TTL),
        },
        Record {
            name: instance,
            data: RecordData::Txt(announcement.txt_record()),
            ttl: ttl.unwrap_or(SERVICE_TTL),
        },
    ];
    records.extend(announcement.addresses.iter().map(|address| Record {
        name: host.clone(),
        data: RecordData::A(*address),
        ttl: ttl.unwrap_or(HOST_TTL),
    }));
    records
}

/// The answer to a query, when it asks about the server: for the service, the instance or its
/// host name.
pub fn answer(announcement: &Announcement, query: &Message) -> Option<Message> {
    if query.is_response {
        return None;
    }
    let records = announcement_records(announcement, None);
    let asks = |record: &Record| {
        query.questions.iter().any(|question| {
            question.name.eq_ignore_ascii_case(&record.name)
                && (question.kind == TYPE_ANY || question.kind == record.data.kind())
        })
    };
    if !records.iter().any(asks) {
        return None;
    }
    Some(Message {
        id: query.id,
        is_response: true,
        // A one-shot query's answer repeats its questions (RFC 6762 6.7).
        questions: query.questions.clone(),
        records,
    })
}

/// What a response tells of servers: each instance found, by its full name, or `None` for
/// one saying goodbye. Its address is the A record of its host, else the response's sender.
pub fn servers_in(message: &Message, sender: SocketAddr) -> Vec<(String, Option<FoundServer>)> {
    if !message.is_response {
        return Vec::new();
    }
    let service = service_name();
    let mut servers = Vec::new();
    for record in &message.records {
        let RecordData::Ptr(instance) = &record.data else {
            continue;
        };
        if !record.name.eq_ignore_ascii_case(&service) {
            continue;
        }
        if record.ttl == 0 {
            servers.push((instance.clone(), None));
            continue;
        }
        let of_instance = |kind: u16| {
            message.records.iter().find(|record| {
                record.name.eq_ignore_ascii_case(instance) && record.data.kind() == kind
            })
        };
        let Some(RecordData::Srv { port, target }) = of_instance(TYPE_SRV).map(|r| &r.data) else {
            continue;
        };
        let Some(RecordData::Txt(txt)) = of_instance(TYPE_TXT).map(|r| &r.data) else {
            continue;
        };
        let address = message.records.iter().find_map(|record| match record.data {
            RecordData::A(address) if record.name.eq_ignore_ascii_case(target) => Some(address),
            _ => None,
        });
        let host = match (address, sender) {
            (Some(address), _) => address.to_string(),
            (None, SocketAddr::V4(sender)) => sender.ip().to_string(),
            (None, SocketAddr::V6(_)) => target.trim_end_matches('.').to_string(),
        };
        if let Some(found) = FoundServer::from_txt(txt, host, *port) {
            servers.push((instance.clone(), Some(found)));
        }
    }
    servers
}

#[cfg(test)]
mod tests {
    use agentz_protocol::network::ServerIdentity;

    use super::*;

    fn announcement() -> Announcement {
        Announcement {
            identity: ServerIdentity {
                machine_id: "machine-1".into(),
                name: "studio".into(),
                version: "0.5.0".into(),
            },
            fingerprint: "cd".repeat(32),
            port: 7401,
            addresses: vec![Ipv4Addr::new(192, 168, 1, 40)],
        }
    }

    fn sender() -> SocketAddr {
        "192.168.1.40:5353".parse().expect("an address")
    }

    #[test]
    fn answers_a_query_for_the_service_and_is_read_back() {
        let query = Message::query(
            7,
            vec![Question {
                name: "_agentz._tcp.local".into(),
                kind: TYPE_PTR,
                unicast: false,
            }],
        );
        let query = Message::decode(&query.encode()).expect("decodes");
        let response = answer(&announcement(), &query).expect("it answers");
        assert_eq!(response.id, 7);
        let response = Message::decode(&response.encode()).expect("decodes");
        assert!(response.is_response);
        let servers = servers_in(&response, sender());
        assert_eq!(servers.len(), 1);
        let (instance, found) = &servers[0];
        assert_eq!(
            instance,
            &format!("{}._agentz._tcp.local", announcement().instance())
        );
        let found = found.as_ref().expect("a server");
        assert_eq!(found.identity.machine_id, "machine-1");
        assert_eq!(found.identity.version, "0.5.0");
        assert_eq!(found.fingerprint, "cd".repeat(32));
        assert_eq!(found.address(), "192.168.1.40:7401");
    }

    #[test]
    fn ignores_other_queries() {
        let query = Message::query(
            1,
            vec![Question {
                name: "_airplay._tcp.local".into(),
                kind: TYPE_PTR,
                unicast: false,
            }],
        );
        assert_eq!(answer(&announcement(), &query), None);
        // Its host name and instance are answered too.
        let query = Message::query(
            2,
            vec![Question {
                name: format!("{}.local", announcement().instance()),
                kind: TYPE_A,
                unicast: true,
            }],
        );
        assert!(answer(&announcement(), &query).is_some());
    }

    #[test]
    fn goodbyes_and_compressed_names() {
        let goodbye = Message {
            id: 0,
            is_response: true,
            questions: Vec::new(),
            records: announcement_records(&announcement(), Some(0)),
        };
        let goodbye = Message::decode(&goodbye.encode()).expect("decodes");
        assert_eq!(
            servers_in(&goodbye, sender()),
            [(
                format!("{}._agentz._tcp.local", announcement().instance()),
                None,
            )]
        );

        // A PTR whose target points back into the question's name, as responders compress.
        let mut bytes = vec![0, 0, 0x84, 0, 0, 1, 0, 1, 0, 0, 0, 0];
        write_name(&mut bytes, "_agentz._tcp.local");
        bytes.extend([0, 12, 0, 1]);
        bytes.extend([0xc0, 12, 0, 12, 0, 1, 0, 0, 0x11, 0x94, 0, 8]);
        bytes.extend([5]);
        bytes.extend(b"other");
        bytes.extend([0xc0, 12]);
        let message = Message::decode(&bytes).expect("decodes");
        assert_eq!(
            message.records[0].data,
            RecordData::Ptr("other._agentz._tcp.local".into())
        );
        assert!(Message::decode(&bytes[..20]).is_err());
    }
}
