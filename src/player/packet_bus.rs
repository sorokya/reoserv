use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
    time::Duration,
};

use anyhow::anyhow;
use bytes::{BufMut, Bytes, BytesMut};
use chrono::Utc;
use eolib::{
    data::{EoSerialize, EoWriter, decode_number, encode_number},
    encrypt::{decrypt_packet, encrypt_packet},
    packet::{Sequencer, generate_sequence_start},
    protocol::net::{PacketAction, PacketFamily},
};
use futures::{SinkExt, StreamExt};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{
        TcpStream,
        tcp::{OwnedReadHalf, OwnedWriteHalf},
    },
    sync::{mpsc, watch},
    task::JoinHandle,
};
use tokio_tungstenite::{WebSocketStream, tungstenite::Message};

use crate::{PACKET_RATE_LIMITS, SETTINGS};

use super::PacketLog;

pub const READER_CHANNEL_CAPACITY: usize = 64;
pub const WRITER_CHANNEL_CAPACITY: usize = 1024;

const WRITE_TIMEOUT: Duration = Duration::from_secs(30);

/// Soft cap on how many bytes the writer will batch into a single `write_all`.
///
/// Packets are drained from the channel with `try_recv` until this many bytes are
/// buffered (or the queue is empty), which cuts syscalls when a burst of packets is
/// already waiting to be written. A single packet may push the batch slightly over
/// the cap, which is fine.
const MAX_BATCH_BYTES: usize = 64 * 1024;

#[allow(clippy::large_enum_variant)]
pub enum Socket {
    Standard(TcpStream),
    Web(WebSocketStream<TcpStream>),
}

pub type WebReader = futures::stream::SplitStream<WebSocketStream<TcpStream>>;
pub type WebWriter = futures::stream::SplitSink<WebSocketStream<TcpStream>, Message>;

#[allow(clippy::large_enum_variant)]
pub enum ReaderHalf {
    Standard(OwnedReadHalf),
    Web(WebReader),
}

#[allow(clippy::large_enum_variant)]
pub enum WriterHalf {
    Standard(OwnedWriteHalf),
    Web(WebWriter),
}

impl Socket {
    pub fn is_websocket(&self) -> bool {
        matches!(self, Socket::Web(_))
    }

    pub fn split(self) -> (ReaderHalf, WriterHalf) {
        match self {
            Socket::Standard(socket) => {
                let (reader, writer) = socket.into_split();
                (ReaderHalf::Standard(reader), WriterHalf::Standard(writer))
            }
            Socket::Web(socket) => {
                let (writer, reader) = socket.split();
                (ReaderHalf::Web(reader), WriterHalf::Web(writer))
            }
        }
    }
}

pub enum IncomingFrame {
    Frame(Bytes),
    Error(io::Error),
}

pub enum Outgoing {
    /// An unframed packet body. Framing and encryption happen in the writer task,
    /// so producers only pay for a cheap, reference-counted `Bytes` clone.
    Packet {
        action: PacketAction,
        family: PacketFamily,
        data: Bytes,
    },
    Close,
}

pub struct PlayerConnection {
    pub packets: mpsc::Receiver<IncomingFrame>,
    pub reader_task: JoinHandle<()>,
    pub writer: mpsc::Sender<Outgoing>,
    pub writer_task: JoinHandle<()>,
    /// Set to `true` once the writer task has finished draining and exited.
    pub writer_closed: watch::Receiver<bool>,
    pub server_enryption_multiple: Arc<AtomicU8>,
    pub is_websocket: bool,
}

impl PlayerConnection {
    pub fn new(socket: Socket) -> Self {
        let is_websocket = socket.is_websocket();
        let (reader_half, writer_half) = socket.split();

        let (reader_tx, packets) = mpsc::channel(READER_CHANNEL_CAPACITY);
        let (writer, writer_rx) = mpsc::channel(WRITER_CHANNEL_CAPACITY);

        let server_enryption_multiple = Arc::new(AtomicU8::new(0));

        let (writer_closed_tx, writer_closed) = watch::channel(false);
        let writer_enryption_multiple = server_enryption_multiple.clone();
        let writer_task = tokio::spawn(async move {
            run_writer(writer_half, writer_rx, writer_enryption_multiple).await;
            let _ = writer_closed_tx.send(true);
        });
        let reader_task = tokio::spawn(run_reader(reader_half, reader_tx));

        Self {
            packets,
            reader_task,
            writer,
            writer_task,
            writer_closed,
            server_enryption_multiple,
            is_websocket,
        }
    }
}

pub struct PacketBus {
    writer: mpsc::Sender<Outgoing>,
    pub log: PacketLog,
    pub missed_pings: i32,
    pub sequencer: Sequencer,
    pub upcoming_sequence_start: i32,
    pub server_enryption_multiple: Arc<AtomicU8>,
    pub client_enryption_multiple: u8,
    pub overflowed: bool,
    min_frame_len: usize,
}

impl PacketBus {
    pub fn new(
        writer: mpsc::Sender<Outgoing>,
        server_enryption_multiple: Arc<AtomicU8>,
        is_websocket: bool,
    ) -> Self {
        let sequencer = Sequencer::new(generate_sequence_start());
        Self {
            writer,
            log: PacketLog::new(),
            missed_pings: 0,
            sequencer,
            upcoming_sequence_start: 0,
            server_enryption_multiple,
            client_enryption_multiple: 0,
            overflowed: false,
            min_frame_len: if is_websocket { 2 } else { 3 },
        }
    }

    pub async fn send<T>(
        &mut self,
        action: PacketAction,
        family: PacketFamily,
        packet: T,
    ) -> anyhow::Result<()>
    where
        T: EoSerialize,
    {
        let mut writer = EoWriter::new();

        packet.serialize(&mut writer)?;

        self.send_buf(action, family, writer.to_byte_array()).await
    }

    pub async fn send_buf(
        &mut self,
        action: PacketAction,
        family: PacketFamily,
        data: Bytes,
    ) -> anyhow::Result<()> {
        // Framing and encryption are deferred to the writer task so the actor only
        // enqueues the cheap, reference-counted payload.
        match self.writer.try_send(Outgoing::Packet {
            action,
            family,
            data,
        }) {
            Ok(()) => Ok(()),
            Err(mpsc::error::TrySendError::Full(_)) => {
                self.overflowed = true;
                Err(anyhow!(
                    "Failed to send packet: connection writer queue full"
                ))
            }
            Err(mpsc::error::TrySendError::Closed(_)) => {
                Err(anyhow!("Failed to send packet: connection writer closed"))
            }
        }
    }

    /// Decrypts and rate-limits a raw frame body read from the connection.
    ///
    /// Frames are kept encrypted until they reach the player actor so the encryption
    /// multiple is read at the same point it was before the reader/writer split.
    pub fn process_frame(&mut self, mut data_buf: Bytes) -> io::Result<Bytes> {
        if data_buf.len() < self.min_frame_len {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Received packet is too short: {}", data_buf.len()),
            ));
        }

        if self.client_enryption_multiple != 0 {
            let mut decrypted = data_buf.to_vec();
            decrypt_packet(&mut decrypted, self.client_enryption_multiple);
            data_buf = Bytes::from(decrypted);
        }

        let packet_rate_limits = PACKET_RATE_LIMITS.load();
        if let Some(rate_limit) = packet_rate_limits.packets.iter().find(|l| {
            l.action == PacketAction::from(data_buf[0])
                && l.family == PacketFamily::from(data_buf[1])
        }) {
            if let Some(last_processed) = self.log.last_processed(&data_buf)
                && Utc::now()
                    .signed_duration_since(last_processed)
                    .num_milliseconds()
                    < rate_limit.limit
            {
                let mut buf = BytesMut::new();
                buf.put_u8(0xfe);
                buf.put_u8(0xfe);

                if data_buf.len() > 2 {
                    buf.put_u8(data_buf[2]);
                }

                return Ok(buf.freeze());
            }

            self.log.add_entry(&data_buf);
        }

        Ok(data_buf)
    }
}

/// Appends a framed (and, when applicable, encrypted) packet to `buf`.
///
/// This is the allocation-free core shared by [`frame_packet`] and the writer task:
/// the writer keeps one `BytesMut` and reuses it across packets. Returns `false` if
/// the packet could not be encoded (in which case `buf` is left untouched).
fn append_frame(
    buf: &mut BytesMut,
    action: PacketAction,
    family: PacketFamily,
    data: &[u8],
    server_enryption_multiple: u8,
) -> bool {
    let packet_size = 2 + data.len();
    let length_bytes = match encode_number(packet_size as i32) {
        Ok(bytes) => bytes,
        Err(e) => {
            tracing::error!("Packet send aborted! Error encoding packet size: {}", e);
            return false;
        }
    };

    let start = buf.len();
    buf.put_slice(length_bytes[0..2].as_ref());
    buf.put_u8(u8::from(action));
    buf.put_u8(u8::from(family));
    buf.put_slice(data);

    // The length header was already written; only the body (action + family +
    // payload) is encrypted. eolib's `encrypt_packet` calls `valid_for_encryption`
    // first, which skips any body whose first two bytes are `[0xff, 0xff]`. Init
    // packets are `PacketAction::Init` (255) + `PacketFamily::Init` (255), so they
    // are never encrypted, matching the protocol.
    if server_enryption_multiple != 0 {
        encrypt_packet(&mut buf[start + 2..], server_enryption_multiple);
    }

    tracing::trace!("Send: {:?}", &buf[start..]);

    true
}

/// Frames and encrypts a packet body, returning the bytes that should be written.
///
/// This is a pure function of its arguments. The writer task uses [`append_frame`]
/// directly with a reusable buffer, but this helper is convenient for tests and
/// callers that want a standalone frame.
#[cfg_attr(not(test), allow(dead_code))]
pub fn frame_packet(
    action: PacketAction,
    family: PacketFamily,
    data: Bytes,
    server_enryption_multiple: u8,
) -> Option<Bytes> {
    let mut buf = BytesMut::with_capacity(2 + 2 + data.len());
    if !append_frame(&mut buf, action, family, &data, server_enryption_multiple) {
        return None;
    }
    Some(buf.freeze())
}

pub async fn run_reader(mut reader: ReaderHalf, tx: mpsc::Sender<IncomingFrame>) {
    let max_packet_length = SETTINGS.load().server.max_packet_length;

    loop {
        let result = match &mut reader {
            ReaderHalf::Standard(reader) => read_tcp_frame(reader, max_packet_length).await,
            ReaderHalf::Web(reader) => read_web_frame(reader, max_packet_length).await,
        };

        let (frame, done) = match result {
            Ok(Some(frame)) => (IncomingFrame::Frame(frame), false),
            Ok(None) => (
                IncomingFrame::Error(io::Error::new(
                    io::ErrorKind::BrokenPipe,
                    "Connection closed",
                )),
                true,
            ),
            Err(e) => (IncomingFrame::Error(e), true),
        };

        if tx.send(frame).await.is_err() {
            break;
        }

        if done {
            break;
        }
    }
}

/// Collects the next batch of packets into `buf`, framing and encrypting each one
/// with the encryption multiple that is current at write time.
///
/// `max_packets` caps how many packets are appended. TCP passes a large value to
/// coalesce up to [`MAX_BATCH_BYTES`] into one `write_all`; WebSocket passes `1`
/// because each websocket `Message::Binary` must contain exactly one EO packet.
///
/// Returns `Some(close_after)` once at least one packet has been appended (or the
/// writer was asked to close), or `None` when the channel is closed and the writer
/// should exit. `close_after` tells the caller to stop after flushing `buf`
/// because an `Outgoing::Close` was reached after the packets preceding it.
///
/// The encryption multiple is read from the shared atomic here rather than when a
/// packet was enqueued, which is safe: the server sends nothing before the init
/// reply, the multiple is stored *before* the init reply is enqueued (see
/// `handlers/init.rs`), and eolib's `encrypt_packet` never encrypts init packets
/// (`PacketAction::Init` + `PacketFamily::Init` are both `0xFF`, and
/// `valid_for_encryption` skips `[0xff, 0xff]`).
async fn next_batch(
    rx: &mut mpsc::Receiver<Outgoing>,
    buf: &mut BytesMut,
    server_enryption_multiple: &AtomicU8,
    max_packets: usize,
) -> Option<bool> {
    buf.clear();

    // Block until there is at least one packet (or close) to write.
    loop {
        match rx.recv().await? {
            Outgoing::Packet {
                action,
                family,
                data,
            } => {
                let multiple = server_enryption_multiple.load(Ordering::Relaxed);
                if append_frame(buf, action, family, &data, multiple) {
                    break;
                }
                // Encoding failed; skip this packet and wait for the next one.
            }
            Outgoing::Close => return Some(true),
        }
    }

    // Opportunistically batch packets that are already queued to cut syscalls.
    // Never do this for WebSocket (`max_packets == 1`): one message == one packet.
    let mut packets = 1;
    let mut close_after = false;
    while packets < max_packets && buf.len() < MAX_BATCH_BYTES {
        match rx.try_recv() {
            Ok(Outgoing::Packet {
                action,
                family,
                data,
            }) => {
                let multiple = server_enryption_multiple.load(Ordering::Relaxed);
                if append_frame(buf, action, family, &data, multiple) {
                    packets += 1;
                }
            }
            Ok(Outgoing::Close) => {
                close_after = true;
                break;
            }
            Err(mpsc::error::TryRecvError::Empty) => break,
            Err(mpsc::error::TryRecvError::Disconnected) => break,
        }
    }

    Some(close_after)
}

/// Drives the writer for any `AsyncWrite` sink (TCP in production, `duplex` in
/// tests), reusing a single buffer across batches.
async fn write_packets<W>(
    writer: &mut W,
    mut rx: mpsc::Receiver<Outgoing>,
    server_enryption_multiple: Arc<AtomicU8>,
) -> io::Result<()>
where
    W: AsyncWrite + Unpin,
{
    let mut buf = BytesMut::new();

    while let Some(close_after) =
        next_batch(&mut rx, &mut buf, &server_enryption_multiple, usize::MAX).await
    {
        if !buf.is_empty() {
            match tokio::time::timeout(WRITE_TIMEOUT, writer.write_all(&buf)).await {
                Ok(result) => result?,
                Err(_) => {
                    return Err(io::Error::new(io::ErrorKind::TimedOut, "write timed out"));
                }
            }
        }

        if close_after {
            break;
        }
    }

    Ok(())
}

pub async fn run_writer(
    mut writer: WriterHalf,
    rx: mpsc::Receiver<Outgoing>,
    server_enryption_multiple: Arc<AtomicU8>,
) {
    match &mut writer {
        WriterHalf::Standard(writer) => {
            if let Err(e) = write_packets(writer, rx, server_enryption_multiple).await {
                tracing::debug!("Failed to write packet: {}", e);
            }

            // Drain is complete (or writing failed) - shut down the write half so
            // the peer sees a clean close after any final packets such as Message_Close.
            let _ = writer.shutdown().await;
        }
        WriterHalf::Web(writer) => {
            let mut buf = BytesMut::new();
            let mut rx = rx;

            while let Some(close_after) =
                next_batch(&mut rx, &mut buf, &server_enryption_multiple, 1).await
            {
                if !buf.is_empty() {
                    // `Message::Binary` needs an owned `Bytes`; freeze the reusable
                    // buffer (zero-copy) and let the next batch reallocate.
                    let payload = buf.split().freeze();
                    let result = match tokio::time::timeout(
                        WRITE_TIMEOUT,
                        writer.send(Message::Binary(payload)),
                    )
                    .await
                    {
                        Ok(result) => result.map_err(io::Error::other),
                        Err(_) => Err(io::Error::new(io::ErrorKind::TimedOut, "write timed out")),
                    };

                    if let Err(e) = result {
                        tracing::debug!("Failed to write packet: {}", e);
                        break;
                    }
                }

                if close_after {
                    break;
                }
            }

            let _ = writer.close().await;
        }
    }
}

/// Whether a frame whose header declares `length` body bytes is longer than the
/// limit. Like the original, the limit counts the whole frame, its 2-byte length
/// header included.
fn exceeds_max_packet_length(length: usize, max_packet_length: usize) -> bool {
    max_packet_length != 0 && length + 2 > max_packet_length
}

async fn read_tcp_frame<R>(reader: &mut R, max_packet_length: usize) -> io::Result<Option<Bytes>>
where
    R: AsyncRead + Unpin,
{
    let mut length_buf = [0u8; 2];
    match reader.read_exact(&mut length_buf).await {
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }

    let length = decode_number(&length_buf);
    if length < 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Invalid packet length: {}", length),
        ));
    }

    let length = length as usize;
    if exceeds_max_packet_length(length, max_packet_length) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "Packet length {} exceeds maximum {}",
                length, max_packet_length
            ),
        ));
    }

    let mut body = vec![0u8; length];
    if !body.is_empty() {
        match reader.read_exact(&mut body).await {
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => {
                return Err(io::Error::new(
                    io::ErrorKind::BrokenPipe,
                    "Connection closed",
                ));
            }
            Err(e) => return Err(e),
        }
    }

    Ok(Some(Bytes::from(body)))
}

async fn read_web_frame(
    reader: &mut WebReader,
    max_packet_length: usize,
) -> io::Result<Option<Bytes>> {
    match reader.next().await {
        Some(Ok(Message::Binary(buf))) => {
            if buf.len() < 4 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("Received packet is too short: {}", buf.len()),
                ));
            }

            let length = decode_number(&buf[..2]);
            if length < 0 || length as usize != buf.len() - 2 {
                tracing::debug!(
                    "Received packet length {} does not match message size {}",
                    length,
                    buf.len() - 2
                );
            }

            if length >= 0 && exceeds_max_packet_length(length as usize, max_packet_length) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "Packet length {} exceeds maximum {}",
                        length, max_packet_length
                    ),
                ));
            }

            Ok(Some(Bytes::copy_from_slice(&buf[2..])))
        }
        // Match the old behaviour: any non-binary message (including close,
        // ping/pong or text) or websocket error closes the connection.
        _ => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_length(frame: &Bytes) -> usize {
        decode_number(&frame[..2]) as usize
    }

    fn assert_body_eq(
        body: &[u8],
        action: PacketAction,
        family: PacketFamily,
        data: &[u8],
        multiple: u8,
    ) {
        let mut decrypted = body.to_vec();
        if multiple != 0 {
            decrypt_packet(&mut decrypted, multiple);
        }

        assert_eq!(decrypted[0], u8::from(action));
        assert_eq!(decrypted[1], u8::from(family));
        assert_eq!(&decrypted[2..], data);
    }

    #[tokio::test]
    async fn frame_split_across_writes_is_reassembled() {
        let (mut client, mut server) = tokio::io::duplex(1024);
        let frame = frame_packet(
            PacketAction::Init,
            PacketFamily::Init,
            Bytes::from_static(b"\x01\x02\x03\x04\x05"),
            0,
        )
        .unwrap();
        let expected = frame[2..].to_vec();

        let writer = tokio::spawn(async move {
            for chunk in frame.chunks(1) {
                client.write_all(chunk).await.unwrap();
            }
        });

        let body = read_tcp_frame(&mut server, 300).await.unwrap().unwrap();
        writer.await.unwrap();

        assert_eq!(body.as_ref(), expected.as_slice());
    }

    #[tokio::test]
    async fn two_frames_in_one_write_are_split() {
        let (mut client, mut server) = tokio::io::duplex(1024);
        let first = frame_packet(
            PacketAction::Init,
            PacketFamily::Init,
            Bytes::from_static(b"\x01\x02"),
            0,
        )
        .unwrap();
        let second = frame_packet(
            PacketAction::Ping,
            PacketFamily::Connection,
            Bytes::from_static(b"\x03\x04\x05"),
            0,
        )
        .unwrap();
        let first_body = first[2..].to_vec();
        let second_body = second[2..].to_vec();

        let mut combined = Vec::new();
        combined.extend_from_slice(&first);
        combined.extend_from_slice(&second);

        client.write_all(&combined).await.unwrap();
        drop(client);

        let got_first = read_tcp_frame(&mut server, 300).await.unwrap().unwrap();
        let got_second = read_tcp_frame(&mut server, 300).await.unwrap().unwrap();

        assert_eq!(got_first.as_ref(), first_body.as_slice());
        assert_eq!(got_second.as_ref(), second_body.as_slice());
        assert!(read_tcp_frame(&mut server, 300).await.unwrap().is_none());
    }

    #[test]
    fn max_packet_length_zero_means_unlimited() {
        assert!(exceeds_max_packet_length(299, 300));
        assert!(!exceeds_max_packet_length(298, 300));
        assert!(!exceeds_max_packet_length(usize::MAX, 0));
    }

    #[tokio::test]
    async fn over_length_frame_is_rejected_before_body_is_read() {
        let (mut client, mut server) = tokio::io::duplex(1024);
        let length_bytes = encode_number(400).unwrap();

        // Only send the length header. If the reader tried to read (or allocate)
        // the declared body, this test would hang instead of failing fast.
        client.write_all(&length_bytes[..2]).await.unwrap();

        let result = tokio::time::timeout(Duration::from_secs(1), read_tcp_frame(&mut server, 300))
            .await
            .expect("reader waited for the over-length body");

        assert!(result.is_err());
    }

    #[tokio::test]
    async fn zero_max_packet_length_allows_large_frames() {
        let (mut client, mut server) = tokio::io::duplex(2048);
        let data = Bytes::from(vec![0x2a; 400]);
        let frame = frame_packet(PacketAction::Init, PacketFamily::Init, data.clone(), 0).unwrap();

        client.write_all(&frame).await.unwrap();
        drop(client);

        let body = read_tcp_frame(&mut server, 0).await.unwrap().unwrap();

        assert_eq!(&body[2..], data.as_ref());
    }

    #[tokio::test]
    async fn framing_and_encryption_round_trip() {
        let multiple = 137;
        let data = Bytes::from_static(b"\x2a\x2b\x2c\x2d");

        let frame = frame_packet(
            PacketAction::Init,
            PacketFamily::Init,
            data.clone(),
            multiple,
        )
        .unwrap();

        assert_eq!(read_length(&frame), frame.len() - 2);
        assert_eq!(frame[2], u8::from(PacketAction::Init));
        assert_eq!(frame[3], u8::from(PacketFamily::Init));

        let mut body = frame[2..].to_vec();
        decrypt_packet(&mut body, multiple);

        assert_eq!(body[0], u8::from(PacketAction::Init));
        assert_eq!(body[1], u8::from(PacketFamily::Init));
        assert_eq!(&body[2..], data.as_ref());
    }

    #[tokio::test]
    async fn zero_multiple_does_not_encrypt() {
        let data = Bytes::from_static(b"\x01\x02\x03");
        let frame = frame_packet(
            PacketAction::Ping,
            PacketFamily::Connection,
            data.clone(),
            0,
        )
        .unwrap();

        assert_eq!(frame[2], u8::from(PacketAction::Ping));
        assert_eq!(frame[3], u8::from(PacketFamily::Connection));
        assert_eq!(&frame[4..], data.as_ref());
    }

    #[tokio::test]
    async fn writer_uses_multiple_current_at_write_time() {
        let (mut client, server) = tokio::io::duplex(4096);
        let (tx, rx) = mpsc::channel(16);
        let multiple = Arc::new(AtomicU8::new(6));

        let first = Bytes::from_static(b"\x01\x02\x03\x04");
        tx.send(Outgoing::Packet {
            action: PacketAction::Ping,
            family: PacketFamily::Connection,
            data: first.clone(),
        })
        .await
        .unwrap();

        // The packet was enqueued while the multiple was 6, but the writer has not
        // started yet. Changing it now must cause the output to be encrypted with 9:
        // the writer reads the multiple at write time, not enqueue time.
        multiple.store(9, Ordering::Relaxed);

        let writer_multiple = multiple.clone();
        let writer_task = tokio::spawn(async move {
            let mut server = server;
            write_packets(&mut server, rx, writer_multiple).await
        });

        let body = read_tcp_frame(&mut client, 300).await.unwrap().unwrap();
        assert_body_eq(
            &body,
            PacketAction::Ping,
            PacketFamily::Connection,
            &first,
            9,
        );

        // A later change is picked up for subsequent packets too.
        let second = Bytes::from_static(b"\x05\x06");
        multiple.store(12, Ordering::Relaxed);
        tx.send(Outgoing::Packet {
            action: PacketAction::Player,
            family: PacketFamily::Walk,
            data: second.clone(),
        })
        .await
        .unwrap();

        let body = read_tcp_frame(&mut client, 300).await.unwrap().unwrap();
        assert_body_eq(&body, PacketAction::Player, PacketFamily::Walk, &second, 12);

        drop(tx);
        writer_task.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn writer_batches_queued_packets_into_one_write() {
        let (mut client, server) = tokio::io::duplex(4096);
        let (tx, rx) = mpsc::channel(16);
        let multiple = Arc::new(AtomicU8::new(0));

        let first = Bytes::from_static(b"\x01\x02");
        let second = Bytes::from_static(b"\x03\x04\x05");
        tx.send(Outgoing::Packet {
            action: PacketAction::Init,
            family: PacketFamily::Init,
            data: first.clone(),
        })
        .await
        .unwrap();
        tx.send(Outgoing::Packet {
            action: PacketAction::Ping,
            family: PacketFamily::Connection,
            data: second.clone(),
        })
        .await
        .unwrap();
        drop(tx);

        let writer_task = tokio::spawn(async move {
            let mut server = server;
            write_packets(&mut server, rx, multiple).await
        });

        let body = read_tcp_frame(&mut client, 300).await.unwrap().unwrap();
        assert_body_eq(&body, PacketAction::Init, PacketFamily::Init, &first, 0);

        let body = read_tcp_frame(&mut client, 300).await.unwrap().unwrap();
        assert_body_eq(
            &body,
            PacketAction::Ping,
            PacketFamily::Connection,
            &second,
            0,
        );

        assert!(read_tcp_frame(&mut client, 300).await.unwrap().is_none());

        writer_task.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn single_packet_mode_yields_one_frame_per_call() {
        let (tx, mut rx) = mpsc::channel(16);
        let multiple = AtomicU8::new(0);

        let packets = [
            (
                PacketAction::Ping,
                PacketFamily::Connection,
                Bytes::from_static(b"\x01\x02"),
            ),
            (
                PacketAction::Player,
                PacketFamily::Walk,
                Bytes::from_static(b"\x03"),
            ),
            (
                PacketAction::Ping,
                PacketFamily::Connection,
                Bytes::from_static(b"\x04\x05\x06"),
            ),
        ];

        for (action, family, data) in &packets {
            tx.send(Outgoing::Packet {
                action: *action,
                family: *family,
                data: data.clone(),
            })
            .await
            .unwrap();
        }
        drop(tx);

        let mut buf = BytesMut::new();
        for (action, family, data) in packets {
            let close_after = next_batch(&mut rx, &mut buf, &multiple, 1).await.unwrap();
            assert!(!close_after);

            // Exactly one frame per call, even though more packets are queued.
            let expected = frame_packet(action, family, data, 0).unwrap();
            assert_eq!(&buf[..], &expected[..]);
        }

        assert!(next_batch(&mut rx, &mut buf, &multiple, 1).await.is_none());
    }

    #[tokio::test]
    async fn writer_completion_signal_fires_after_close() {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let addr = listener.local_addr().unwrap();
        let client_task =
            tokio::spawn(async move { tokio::net::TcpStream::connect(addr).await.unwrap() });

        let (server, _) = listener.accept().await.unwrap();
        let client = client_task.await.unwrap();

        let connection = PlayerConnection::new(Socket::Standard(server));
        let mut writer_closed = connection.writer_closed.clone();
        assert!(!*writer_closed.borrow());

        connection.writer.send(Outgoing::Close).await.unwrap();

        tokio::time::timeout(
            Duration::from_secs(5),
            writer_closed.wait_for(|closed| *closed),
        )
        .await
        .expect("writer did not signal completion")
        .unwrap();
        assert!(*writer_closed.borrow());

        connection.writer_task.await.unwrap();
        connection.reader_task.abort();
        drop(client);
    }
}
