//! The SNMP check: an SNMP v2c `GET` of one OID over UDP, the value the agent
//! answers compared with the check's expectation.
//!
//! The messages are BER, encoded and decoded here: the `GET` request and the
//! value types of RFC 3416. The check uses no SNMP crate.

use std::{
    fmt::{self, Write as _},
    net::{Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::atomic::{AtomicI32, Ordering},
    time::{Duration, Instant},
};

use serde_json::Value;
use tokio::{
    net::{UdpSocket, lookup_host},
    time,
};
use valycheck_core::{Oid, Outcome, SnmpCheck};

use crate::{down, quote, up};

/// The BER tags an SNMP v2c `GET` uses.
mod tag {
    pub(super) const INTEGER: u8 = 0x02;
    pub(super) const OCTET_STRING: u8 = 0x04;
    pub(super) const NULL: u8 = 0x05;
    pub(super) const OID: u8 = 0x06;
    pub(super) const SEQUENCE: u8 = 0x30;
    pub(super) const IP_ADDRESS: u8 = 0x40;
    pub(super) const COUNTER32: u8 = 0x41;
    pub(super) const GAUGE32: u8 = 0x42;
    pub(super) const TIME_TICKS: u8 = 0x43;
    pub(super) const OPAQUE: u8 = 0x44;
    pub(super) const COUNTER64: u8 = 0x46;
    pub(super) const NO_SUCH_OBJECT: u8 = 0x80;
    pub(super) const NO_SUCH_INSTANCE: u8 = 0x81;
    pub(super) const END_OF_MIB_VIEW: u8 = 0x82;
    pub(super) const GET_REQUEST: u8 = 0xa0;
    pub(super) const RESPONSE: u8 = 0xa2;
}

/// The `version` field of an SNMP v2c message.
const VERSION_2C: i64 = 1;

/// The largest datagram read.
const MAX_DATAGRAM: usize = 65_535;

/// The most arcs of an agent's OID a down reason quotes: a datagram can hold
/// an OID of tens of thousands of arcs.
const MAX_SHOWN_ARCS: usize = 32;

/// The error-status names of RFC 3416, by value.
const ERROR_STATUS: [&str; 19] = [
    "noError",
    "tooBig",
    "noSuchName",
    "badValue",
    "readOnly",
    "genErr",
    "noAccess",
    "wrongType",
    "wrongLength",
    "wrongEncoding",
    "wrongValue",
    "noCreation",
    "inconsistentValue",
    "resourceUnavailable",
    "commitFailed",
    "undoFailed",
    "authorizationError",
    "notWritable",
    "inconsistentName",
];

/// Asks the agent at the check's `host:port` for its OID, once. Up when
/// it answers within `timeout` with a value that meets the check's
/// expectation, if it has one. A lost datagram is not sent again: the
/// monitor's retries cover it.
pub(crate) async fn run(check: &SnmpCheck, timeout: Duration) -> Outcome {
    let target = quote::address(check.host.as_str(), check.port);
    let oid = &check.oid;
    let start = Instant::now();
    let value = match time::timeout(timeout, get(check)).await {
        Ok(Ok(value)) => value,
        Ok(Err(err)) => return down(format!("asking {target} for {oid} failed: {err}")),
        Err(_elapsed) => {
            return down(format!(
                "asking {target} for {oid} timed out after {timeout:?} (an agent drops a request \
                 with a wrong community)"
            ));
        }
    };
    let latency = start.elapsed();
    match check.expect.as_ref().map(|expect| expect.evaluate(oid, &value)) {
        Some(Err(reason)) => down(reason.to_string()),
        None | Some(Ok(())) => up(latency),
    }
}

/// Why the agent's value could not be read.
#[derive(Debug)]
enum Error {
    /// Resolving, sending or receiving failed.
    Io(std::io::Error),
    /// The host name resolved to no address.
    NoAddress,
    /// The datagram is not an SNMP v2c response.
    Malformed,
    /// A response to another request, which is ignored.
    OtherRequest,
    /// The agent answered with a non-zero error-status.
    Agent(i64),
    /// The response is for another object than the one asked for.
    OtherObject(String),
    /// The agent has no such object, no such instance or no more MIB.
    Exception(&'static str),
    /// A value type outside RFC 3416.
    UnknownType(u8),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "{err}"),
            Self::NoAddress => f.write_str("the host has no address"),
            Self::Malformed => f.write_str("the answer is not an SNMP v2c response"),
            Self::OtherRequest => f.write_str("the answer is for another request"),
            Self::Agent(status) => {
                let name = usize::try_from(*status).ok().and_then(|i| ERROR_STATUS.get(i));
                match name {
                    Some(name) => write!(f, "the agent answered {name}"),
                    None => write!(f, "the agent answered error-status {status}"),
                }
            }
            Self::OtherObject(oid) => write!(f, "the answer is for another object, {oid}"),
            Self::Exception(what) => f.write_str(what),
            Self::UnknownType(tag) => write!(f, "the value has an unknown type 0x{tag:02x}"),
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}

/// Sends one `GetRequest` and waits for its response, ignoring answers to
/// other requests.
async fn get(check: &SnmpCheck) -> Result<Value, Error> {
    let addr =
        lookup_host((check.host.as_str(), check.port)).await?.next().ok_or(Error::NoAddress)?;
    let local: SocketAddr = if addr.is_ipv4() {
        (Ipv4Addr::UNSPECIFIED, 0).into()
    } else {
        (Ipv6Addr::UNSPECIFIED, 0).into()
    };
    let socket = UdpSocket::bind(local).await?;
    // Connected, so only the agent's datagrams arrive, and an ICMP port
    // unreachable fails the receive at once.
    socket.connect(addr).await?;
    let id = request_id();
    socket.send(&request(id, &check.community, &check.oid)).await?;
    let mut buf = vec![0_u8; MAX_DATAGRAM];
    loop {
        let len = socket.recv(&mut buf).await?;
        match response(buf.get(..len).unwrap_or_default(), id, &check.oid) {
            Err(Error::OtherRequest) => {}
            result => return result,
        }
    }
}

/// A request-id not used before by this process (until it wraps), never
/// negative.
fn request_id() -> i32 {
    static NEXT: AtomicI32 = AtomicI32::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed) & i32::MAX
}

/// An SNMP v2c `GetRequest` for `oid`.
fn request(id: i32, community: &str, oid: &Oid) -> Vec<u8> {
    let varbind =
        tlv(tag::SEQUENCE, &[tlv(tag::OID, &encode_oid(oid.arcs())), tlv(tag::NULL, &[])].concat());
    let pdu = [integer(id.into()), integer(0), integer(0), tlv(tag::SEQUENCE, &varbind)].concat();
    let message = [
        integer(VERSION_2C),
        tlv(tag::OCTET_STRING, community.as_bytes()),
        tlv(tag::GET_REQUEST, &pdu),
    ]
    .concat();
    tlv(tag::SEQUENCE, &message)
}

/// The value of the response in `datagram` to request `id` for `oid`.
fn response(datagram: &[u8], id: i32, oid: &Oid) -> Result<Value, Error> {
    let mut message = Reader(Reader(datagram).expect(tag::SEQUENCE)?);
    if decode_integer(message.expect(tag::INTEGER)?)? != VERSION_2C {
        return Err(Error::Malformed);
    }
    message.expect(tag::OCTET_STRING)?;
    let mut pdu = Reader(message.expect(tag::RESPONSE)?);
    if decode_integer(pdu.expect(tag::INTEGER)?)? != i64::from(id) {
        return Err(Error::OtherRequest);
    }
    let status = decode_integer(pdu.expect(tag::INTEGER)?)?;
    pdu.expect(tag::INTEGER)?;
    if status != 0 {
        return Err(Error::Agent(status));
    }
    let mut varbinds = Reader(pdu.expect(tag::SEQUENCE)?);
    let mut varbind = Reader(varbinds.expect(tag::SEQUENCE)?);
    let answered = decode_oid(varbind.expect(tag::OID)?)?;
    if answered != oid.arcs() {
        return Err(Error::OtherObject(shown(&answered)));
    }
    let (tag, bytes) = varbind.read()?;
    value(tag, bytes)
}

/// A varbind's value as the check compares it: numbers for the integer
/// types, text for the rest.
fn value(tag: u8, bytes: &[u8]) -> Result<Value, Error> {
    Ok(match tag {
        tag::INTEGER => decode_integer(bytes)?.into(),
        tag::COUNTER32 | tag::GAUGE32 | tag::TIME_TICKS | tag::COUNTER64 => {
            decode_unsigned(bytes)?.into()
        }
        tag::OCTET_STRING => match std::str::from_utf8(bytes) {
            Ok(text) => text.into(),
            Err(_) => hex(bytes).into(),
        },
        tag::OPAQUE => hex(bytes).into(),
        tag::NULL => Value::Null,
        tag::OID => dotted(&decode_oid(bytes)?).into(),
        tag::IP_ADDRESS => {
            let octets: [u8; 4] = bytes.try_into().map_err(|_| Error::Malformed)?;
            Ipv4Addr::from(octets).to_string().into()
        }
        tag::NO_SUCH_OBJECT => return Err(Error::Exception("no such object")),
        tag::NO_SUCH_INSTANCE => return Err(Error::Exception("no such instance")),
        tag::END_OF_MIB_VIEW => return Err(Error::Exception("end of MIB view")),
        other => return Err(Error::UnknownType(other)),
    })
}

/// A BER type-length-value.
fn tlv(tag: u8, value: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(value.len().saturating_add(10));
    out.push(tag);
    match u8::try_from(value.len()) {
        Ok(len) if len < 0x80 => out.push(len),
        _ => {
            let len = value.len().to_be_bytes();
            let digits = len.get(len.iter().take_while(|&&b| b == 0).count()..).unwrap_or_default();
            out.push(0x80 | u8::try_from(digits.len()).unwrap_or_default());
            out.extend_from_slice(digits);
        }
    }
    out.extend_from_slice(value);
    out
}

/// A BER INTEGER, in the fewest bytes.
fn integer(value: i64) -> Vec<u8> {
    let bytes = value.to_be_bytes();
    // A leading byte that only repeats the sign of the next one is dropped.
    let redundant = bytes
        .windows(2)
        .take_while(|pair| {
            matches!(pair, [0x00, next] if next & 0x80 == 0)
                || matches!(pair, [0xff, next] if next & 0x80 != 0)
        })
        .count();
    tlv(tag::INTEGER, bytes.get(redundant..).unwrap_or_default())
}

/// The content of a BER OBJECT IDENTIFIER: the first two arcs as one
/// subidentifier, then the rest, each in base 128.
///
/// BER packs the first two arcs into one subidentifier (X.690, 8.19.4):
/// `40 * a + b` when the first arc is 0 or 1, and `80 + b` when it is 2. The
/// multiplication gives both, since `40 * 2` is 80. The numbers are the wire
/// format's own: another value is an OID no agent understands.
fn encode_oid(arcs: &[u32]) -> Vec<u8> {
    let (first, rest) = match arcs {
        [a, b, rest @ ..] => (u64::from(*a).saturating_mul(40).saturating_add(u64::from(*b)), rest),
        _ => (0, arcs),
    };
    let subidentifiers = std::iter::once(first).chain(rest.iter().copied().map(u64::from));
    let mut out = Vec::new();
    for subidentifier in subidentifiers {
        // Seven bits per byte, least significant group first, the high bit set
        // on all but the last byte sent.
        let mut groups = Vec::new();
        let mut remaining = subidentifier;
        loop {
            let high = if groups.is_empty() { 0 } else { 0x80 };
            groups.push(u8::try_from(remaining & 0x7f).unwrap_or_default() | high);
            remaining = remaining.checked_shr(7).unwrap_or_default();
            if remaining == 0 {
                break;
            }
        }
        out.extend(groups.iter().rev());
    }
    out
}

/// The arcs of a BER OBJECT IDENTIFIER's content.
///
/// The first subidentifier holds two arcs (see [`encode_oid`]): below 40 it
/// is root arc 0, from 40 to 80 root arc 1 less 40, and from 80 up root arc
/// 2 less 80. A subidentifier is therefore allowed up to `2 * u32::MAX`,
/// twice an arc's maximum: the first must decode before the split, and the
/// `u32::try_from` after it then rejects every arc that does not fit.
fn decode_oid(bytes: &[u8]) -> Result<Vec<u32>, Error> {
    let mut subids = Vec::new();
    let mut current: u64 = 0;
    for (i, byte) in bytes.iter().enumerate() {
        current = current
            .checked_mul(128)
            .and_then(|c| c.checked_add(u64::from(byte & 0x7f)))
            .filter(|c| *c <= u64::from(u32::MAX).saturating_mul(2))
            .ok_or(Error::Malformed)?;
        if byte & 0x80 == 0 {
            subids.push(current);
            current = 0;
        } else if i.checked_add(1) == Some(bytes.len()) {
            return Err(Error::Malformed);
        }
    }
    let Some((&first, rest)) = subids.split_first() else { return Err(Error::Malformed) };
    let (a, b) = match first {
        0..40 => (0, first),
        40..80 => (1, first.saturating_sub(40)),
        _ => (2, first.saturating_sub(80)),
    };
    std::iter::once(a)
        .chain(std::iter::once(b))
        .chain(rest.iter().copied())
        .map(|arc| u32::try_from(arc).map_err(|_| Error::Malformed))
        .collect()
}

/// A BER INTEGER's content, at most eight bytes, two's complement.
fn decode_integer(bytes: &[u8]) -> Result<i64, Error> {
    let first = bytes.first().ok_or(Error::Malformed)?;
    let fill = if first & 0x80 == 0 { 0x00 } else { 0xff };
    let mut buf = [fill; 8];
    let start = buf.len().checked_sub(bytes.len()).ok_or(Error::Malformed)?;
    buf.get_mut(start..).ok_or(Error::Malformed)?.copy_from_slice(bytes);
    Ok(i64::from_be_bytes(buf))
}

/// An unsigned type's content (`Counter32`, `Gauge32`, `TimeTicks`, `Counter64`).
/// Its leading zero bytes are skipped, and a value without the zero byte a
/// set high bit needs is read as unsigned, as agents send that too.
fn decode_unsigned(bytes: &[u8]) -> Result<u64, Error> {
    if bytes.is_empty() {
        return Err(Error::Malformed);
    }
    let digits = bytes.get(bytes.iter().take_while(|&&b| b == 0).count()..).unwrap_or_default();
    let mut buf = [0_u8; 8];
    let start = buf.len().checked_sub(digits.len()).ok_or(Error::Malformed)?;
    buf.get_mut(start..).ok_or(Error::Malformed)?.copy_from_slice(digits);
    Ok(u64::from_be_bytes(buf))
}

fn dotted(arcs: &[u32]) -> String {
    arcs.iter().map(u32::to_string).collect::<Vec<_>>().join(".")
}

/// `arcs` dotted, cut to [`MAX_SHOWN_ARCS`] and marked with `…` when cut.
fn shown(arcs: &[u32]) -> String {
    match arcs.get(..MAX_SHOWN_ARCS) {
        Some(head) if head.len() < arcs.len() => format!("{}…", dotted(head)),
        _ => dotted(arcs),
    }
}

/// `bytes` as `0x` and two lower-case hex digits each.
fn hex(bytes: &[u8]) -> String {
    let mut text = String::from("0x");
    for byte in bytes {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

/// Reads BER type-length-values off the front of a slice.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    /// The next tag and value. Lengths may be short or long form (up to four
    /// bytes); the indefinite form is not allowed in SNMP.
    fn read(&mut self) -> Result<(u8, &'a [u8]), Error> {
        let (&tag, rest) = self.0.split_first().ok_or(Error::Malformed)?;
        let (&first, rest) = rest.split_first().ok_or(Error::Malformed)?;
        let (len, rest) = if first & 0x80 == 0 {
            (usize::from(first), rest)
        } else {
            let count = usize::from(first & 0x7f);
            if !(1..=4).contains(&count) {
                return Err(Error::Malformed);
            }
            let (digits, rest) = rest.split_at_checked(count).ok_or(Error::Malformed)?;
            let len = digits
                .iter()
                .try_fold(0_usize, |len, &d| len.checked_mul(256)?.checked_add(usize::from(d)))
                .ok_or(Error::Malformed)?;
            (len, rest)
        };
        let (value, rest) = rest.split_at_checked(len).ok_or(Error::Malformed)?;
        self.0 = rest;
        Ok((tag, value))
    }

    /// The next value, which must have `tag`.
    fn expect(&mut self, tag: u8) -> Result<&'a [u8], Error> {
        match self.read()? {
            (found, value) if found == tag => Ok(value),
            _ => Err(Error::Malformed),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{assert_matches, sync::Arc};

    use proptest::{collection::vec, prelude::*};
    use valycheck_core::{Cmp, SnmpExpect, Verdict};

    use super::*;
    use crate::tests::reason;

    const SHORT: Duration = Duration::from_millis(300);

    fn oid(text: &str) -> Oid {
        text.parse().unwrap()
    }

    /// A response to request `id` with `status`, binding `oid` to the
    /// encoded `value`.
    fn answer(id: i32, status: i64, oid: &Oid, value: &[u8]) -> Vec<u8> {
        answer_arcs(id, status, oid.arcs(), value)
    }

    /// [`answer`] for any arcs, even more than an [`Oid`] allows.
    fn answer_arcs(id: i32, status: i64, arcs: &[u32], value: &[u8]) -> Vec<u8> {
        let varbind =
            tlv(tag::SEQUENCE, &[tlv(tag::OID, &encode_oid(arcs)), value.to_vec()].concat());
        let pdu = [integer(id.into()), integer(status), integer(0), tlv(tag::SEQUENCE, &varbind)]
            .concat();
        let message =
            [integer(VERSION_2C), tlv(tag::OCTET_STRING, b"public"), tlv(tag::RESPONSE, &pdu)]
                .concat();
        tlv(tag::SEQUENCE, &message)
    }

    #[test]
    fn the_request_is_what_net_snmp_sends() {
        // snmpget -v2c -c public host 1.3.6.1.2.1.1.3.0, with request-id 0x1234.
        let expected = [
            0x30, 0x27, 0x02, 0x01, 0x01, 0x04, 0x06, b'p', b'u', b'b', b'l', b'i', b'c', 0xa0,
            0x1a, 0x02, 0x02, 0x12, 0x34, 0x02, 0x01, 0x00, 0x02, 0x01, 0x00, 0x30, 0x0e, 0x30,
            0x0c, 0x06, 0x08, 0x2b, 0x06, 0x01, 0x02, 0x01, 0x01, 0x03, 0x00, 0x05, 0x00,
        ];
        assert_eq!(request(0x1234, "public", &oid("1.3.6.1.2.1.1.3.0")), expected);
    }

    #[test]
    fn integers_take_the_fewest_bytes() {
        for (value, content) in [
            (0, &[0x00][..]),
            (127, &[0x7f][..]),
            (128, &[0x00, 0x80][..]),
            (256, &[0x01, 0x00][..]),
            (-1, &[0xff][..]),
            (-128, &[0x80][..]),
            (-129, &[0xff, 0x7f][..]),
            (i64::from(i32::MAX), &[0x7f, 0xff, 0xff, 0xff][..]),
        ] {
            assert_eq!(integer(value), tlv(tag::INTEGER, content), "{value}");
            assert_eq!(decode_integer(content).unwrap(), value);
        }
        assert!(decode_integer(&[]).is_err());
        assert!(decode_integer(&[0; 9]).is_err());
    }

    #[test]
    fn long_lengths_use_the_long_form() {
        let long = tlv(tag::OCTET_STRING, &[7; 300]);
        assert_eq!(long.get(..4), Some(&[0x04, 0x82, 0x01, 0x2c][..]));
        let (found, value) = Reader(&long).read().unwrap();
        assert_eq!((found, value.len()), (tag::OCTET_STRING, 300));
        // A long-form length where the short one would do is accepted too.
        assert_eq!(
            Reader(&[0x04, 0x81, 0x01, 0x61]).read().unwrap(),
            (tag::OCTET_STRING, &b"a"[..])
        );
        for bad in [
            &[0x04, 0x80, 0x00][..],
            &[0x04, 0x85, 1, 0, 0, 0, 0][..],
            &[0x04, 0x02, 0x61][..],
            &[0x04][..],
        ] {
            assert!(Reader(bad).read().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn oids_round_trip_through_ber() {
        for text in ["1.3.6.1.2.1.1.3.0", "0.0", "1.39.127.128.16383.16384", "2.999.4294967295"] {
            let arcs = oid(text).arcs().to_vec();
            assert_eq!(decode_oid(&encode_oid(&arcs)).unwrap(), arcs, "{text}");
        }
        assert_eq!(encode_oid(oid("2.999.3").arcs()), [0x88, 0x37, 0x03]);
        assert!(decode_oid(&[]).is_err());
        assert!(decode_oid(&[0x2b, 0x86]).is_err());
        assert!(decode_oid(&[0x2b, 0x90, 0x80, 0x80, 0x80, 0x00]).is_err());
    }

    #[test]
    fn values_read_as_numbers_or_text() {
        let sys = oid("1.3.6.1.2.1.1.3.0");
        let cases: [(Vec<u8>, Value); 10] = [
            (integer(-5), (-5).into()),
            (tlv(tag::COUNTER32, &[0x00, 0xff, 0xff, 0xff, 0xff]), u32::MAX.into()),
            (tlv(tag::GAUGE32, &[0xff, 0xff, 0xff, 0xff]), u32::MAX.into()),
            (tlv(tag::TIME_TICKS, &[0x01, 0x00]), 256.into()),
            (
                tlv(tag::COUNTER64, &[0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]),
                u64::MAX.into(),
            ),
            (tlv(tag::OCTET_STRING, b"core-sw1"), "core-sw1".into()),
            (tlv(tag::OCTET_STRING, &[0x00, 0x1a, 0xff]), "0x001aff".into()),
            (tlv(tag::OID, &encode_oid(sys.arcs())), "1.3.6.1.2.1.1.3.0".into()),
            (tlv(tag::IP_ADDRESS, &[192, 0, 2, 1]), "192.0.2.1".into()),
            (tlv(tag::NULL, &[]), Value::Null),
        ];
        for (encoded, expected) in cases {
            let got = response(&answer(7, 0, &sys, &encoded), 7, &sys).unwrap();
            assert_eq!(got, expected, "{encoded:02x?}");
        }
    }

    #[test]
    fn unusable_responses_say_why() {
        let sys = oid("1.3.6.1.2.1.1.3.0");
        let null = tlv(tag::NULL, &[]);
        let message = |datagram: &[u8], id| response(datagram, id, &sys).unwrap_err().to_string();
        assert_eq!(
            message(&answer(7, 0, &sys, &tlv(tag::NO_SUCH_OBJECT, &[])), 7),
            "no such object"
        );
        assert_eq!(
            message(&answer(7, 0, &sys, &tlv(tag::NO_SUCH_INSTANCE, &[])), 7),
            "no such instance"
        );
        assert_eq!(
            message(&answer(7, 0, &sys, &tlv(tag::END_OF_MIB_VIEW, &[])), 7),
            "end of MIB view"
        );
        assert_eq!(message(&answer(7, 2, &sys, &null), 7), "the agent answered noSuchName");
        assert_eq!(message(&answer(7, 99, &sys, &null), 7), "the agent answered error-status 99");
        assert_eq!(
            message(&answer(7, 0, &oid("1.3.6.1"), &null), 7),
            "the answer is for another object, 1.3.6.1"
        );
        assert_eq!(
            message(&answer(7, 0, &sys, &tlv(0x47, &[])), 7),
            "the value has an unknown type 0x47"
        );
        assert_matches!(response(&answer(8, 0, &sys, &null), 7, &sys), Err(Error::OtherRequest));
        let full = answer(7, 0, &sys, &integer(1));
        for len in 0..full.len() {
            let cut = full.get(..len).unwrap();
            assert_matches!(response(cut, 7, &sys), Err(Error::Malformed), "{len}");
        }
        // A v1 message, and a request echoed back, are not v2c responses.
        let v1 = [integer(0), full.get(5..).unwrap().to_vec()].concat();
        assert_matches!(response(&tlv(tag::SEQUENCE, &v1), 7, &sys), Err(Error::Malformed));
        let echoed = request(7, "public", &sys);
        assert_matches!(response(&echoed, 7, &sys), Err(Error::Malformed));
    }

    #[test]
    fn a_long_answered_oid_is_cut_in_the_reason() {
        let sys = oid("1.3.6.1.2.1.1.3.0");
        let arcs = [vec![1, 3], vec![u32::MAX; 10_000]].concat();
        let datagram = answer_arcs(7, 0, &arcs, &tlv(tag::NULL, &[]));
        let err = response(&datagram, 7, &sys).unwrap_err();
        assert_matches!(&err, Error::OtherObject(_));
        let text = err.to_string();
        let longest_arc = u32::MAX.to_string().len().saturating_add(1);
        let frame = "the answer is for another object, …";
        assert!(
            text.len() <= MAX_SHOWN_ARCS.saturating_mul(longest_arc).saturating_add(frame.len()),
            "{} bytes: {text}",
            text.len()
        );
        assert!(text.starts_with("the answer is for another object, 1.3.4294967295."), "{text}");
        assert!(text.ends_with(".4294967295…"), "{text}");
    }

    /// An agent on a local port that answers each request with `value` (an
    /// encoded value), first sending an answer to some other request.
    async fn agent(value: Vec<u8>) -> SocketAddr {
        let socket = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
        let addr = socket.local_addr().unwrap();
        tokio::spawn(async move {
            let mut buf = [0_u8; 1500];
            loop {
                let (len, peer) = socket.recv_from(&mut buf).await.unwrap();
                let mut message = Reader(Reader(&buf[..len]).expect(tag::SEQUENCE).unwrap());
                message.expect(tag::INTEGER).unwrap();
                message.expect(tag::OCTET_STRING).unwrap();
                let mut pdu = Reader(message.expect(tag::GET_REQUEST).unwrap());
                let id = i32::try_from(decode_integer(pdu.expect(tag::INTEGER).unwrap()).unwrap())
                    .unwrap();
                pdu.expect(tag::INTEGER).unwrap();
                pdu.expect(tag::INTEGER).unwrap();
                let mut varbind = Reader(
                    Reader(pdu.expect(tag::SEQUENCE).unwrap()).expect(tag::SEQUENCE).unwrap(),
                );
                let oid =
                    Oid::try_from(dotted(&decode_oid(varbind.expect(tag::OID).unwrap()).unwrap()))
                        .unwrap();
                let stale = answer(id.wrapping_add(1000), 0, &oid, &integer(0));
                socket.send_to(&stale, peer).await.unwrap();
                socket.send_to(&answer(id, 0, &oid, &value), peer).await.unwrap();
            }
        });
        addr
    }

    fn check(addr: SocketAddr, expect: Option<SnmpExpect>) -> SnmpCheck {
        SnmpCheck {
            host: addr.ip().to_string().parse().unwrap(),
            port: addr.port(),
            community: "public".to_owned(),
            oid: oid("1.3.6.1.2.1.2.2.1.8.1"),
            expect,
        }
    }

    #[tokio::test]
    async fn an_answer_meeting_the_expectation_is_up() {
        let addr = agent(integer(1)).await;
        let expect = SnmpExpect { op: Cmp::Eq, value: 1.into() };
        let outcome = run(&check(addr, Some(expect)), SHORT).await;
        assert_eq!(outcome.verdict, Verdict::Up);
        assert!(outcome.latency.is_some());
        assert_eq!(run(&check(addr, None), SHORT).await.verdict, Verdict::Up);
    }

    #[tokio::test]
    async fn an_answer_failing_the_expectation_is_down() {
        let addr = agent(integer(2)).await;
        let expect = SnmpExpect { op: Cmp::Eq, value: 1.into() };
        let outcome = run(&check(addr, Some(expect)), SHORT).await;
        assert_eq!(reason(&outcome), "1.3.6.1.2.1.2.2.1.8.1 is 2, expected == 1");
    }

    #[tokio::test]
    async fn a_missing_object_is_down() {
        let addr = agent(tlv(tag::NO_SUCH_INSTANCE, &[])).await;
        let outcome = run(&check(addr, None), SHORT).await;
        let expected = format!("asking {addr} for 1.3.6.1.2.1.2.2.1.8.1 failed: no such instance");
        assert_eq!(reason(&outcome), expected);
    }

    #[tokio::test]
    async fn a_silent_agent_times_out() {
        let silent = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let outcome = run(&check(silent.local_addr().unwrap(), None), SHORT).await;
        assert!(reason(&outcome).contains("timed out after 300ms"), "{outcome:?}");
    }

    #[tokio::test]
    async fn a_closed_port_is_down() {
        let addr = UdpSocket::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap();
        // The socket is dropped: nothing listens on `addr` any more.
        let outcome = run(&check(addr, None), Duration::from_secs(5)).await;
        assert!(reason(&outcome).contains("failed"), "{outcome:?}");
    }

    /// The arcs of any OID BER can encode: a first arc of 0 or 1 takes a
    /// second below 40, a first arc of 2 any second.
    fn any_arcs() -> impl Strategy<Value = Vec<u32>> {
        let head = prop_oneof![(0_u32..=1, 0_u32..40), (Just(2_u32), any::<u32>())];
        (head, vec(any::<u32>(), 0..16)).prop_map(|((a, b), rest)| [vec![a, b], rest].concat())
    }

    proptest! {
        #[test]
        fn any_oid_round_trips(arcs in any_arcs()) {
            prop_assert_eq!(decode_oid(&encode_oid(&arcs)).unwrap(), arcs);
        }

        #[test]
        fn any_integer_round_trips(value in any::<i64>()) {
            let encoded = integer(value);
            let mut reader = Reader(&encoded);
            prop_assert_eq!(decode_integer(reader.expect(tag::INTEGER).unwrap()).unwrap(), value);
            prop_assert!(reader.0.is_empty());
        }

        /// Up to 70 000 bytes, so short, one-, two- and three-byte long-form
        /// lengths all occur; what follows the value is left to read.
        #[test]
        fn any_tlv_round_trips(
            found in any::<u8>(),
            value in vec(any::<u8>(), 0..70_000),
            rest in vec(any::<u8>(), 0..8),
        ) {
            let encoded = [tlv(found, &value), rest.clone()].concat();
            let mut reader = Reader(&encoded);
            prop_assert_eq!(reader.read().unwrap(), (found, value.as_slice()));
            prop_assert_eq!(reader.0, rest.as_slice());
        }

        #[test]
        fn any_datagram_is_read_without_panicking(datagram in vec(any::<u8>(), 0..512)) {
            let _ = response(&datagram, 7, &oid("1.3.6.1.2.1.1.3.0"));
        }

        /// A valid response with some bytes changed explores deeper than
        /// random bytes, which rarely get past the first tag.
        #[test]
        fn any_corrupted_response_is_read_without_panicking(
            changes in vec((any::<prop::sample::Index>(), any::<u8>()), 1..8),
        ) {
            let sys = oid("1.3.6.1.2.1.1.3.0");
            let mut datagram = answer(7, 0, &sys, &tlv(tag::COUNTER64, &[0xff; 9]));
            for (at, byte) in changes {
                let at = at.index(datagram.len());
                datagram[at] = byte;
            }
            let _ = response(&datagram, 7, &sys);
        }
    }

    #[test]
    fn request_ids_are_never_negative() {
        assert!((0..1000).map(|_| request_id()).all(|id| id >= 0));
    }
}
