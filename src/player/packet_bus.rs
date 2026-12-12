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
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    net::{
        TcpStream,
        tcp::{OwnedReadHalf, OwnedWriteHalf},
    },
    sync::mpsc,
    task::JoinHandle,
};
use tokio_tungstenite::{WebSocketStream, tungstenite::Message};

use crate::PACKET_RATE_LIMITS;

use super::PacketLog;

pub const READER_CHANNEL_CAPACITY: usize = 64;
pub const WRITER_CHANNEL_CAPACITY: usize = 1024;

const WRITE_TIMEOUT: Duration = Duration::from_secs(30);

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
    Frame(Bytes),
    Close,
}

pub struct PlayerConnection {
    pub packets: mpsc::Receiver<IncomingFrame>,
    pub reader_task: JoinHandle<()>,
    pub writer: mpsc::Sender<Outgoing>,
    pub writer_task: JoinHandle<()>,
    pub server_enryption_multiple: Arc<AtomicU8>,
    pub is_websocket: bool,
}

impl PlayerConnection {
    pub fn new(socket: Socket) -> Self {
        let is_websocket = socket.is_websocket();
        let (reader_half, writer_half) = socket.split();

        let (reader_tx, packets) = mpsc::channel(READER_CHANNEL_CAPACITY);
        let (writer, writer_rx) = mpsc::channel(WRITER_CHANNEL_CAPACITY);

        let writer_task = tokio::spawn(run_writer(writer_half, writer_rx));
        let reader_task = tokio::spawn(run_reader(reader_half, reader_tx));

        Self {
            packets,
            reader_task,
            writer,
            writer_task,
            server_enryption_multiple: Arc::new(AtomicU8::new(0)),
            is_websocket,
        }
    }
}

pub struct PacketBus {
    writer: mpsc::Sender<Outgoing>,
    pub log: PacketLog,
    pub need_pong: bool,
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
            need_pong: false,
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
        let server_enryption_multiple = self.server_enryption_multiple.load(Ordering::Relaxed);
        let Some(buf) = frame_packet(action, family, data, server_enryption_multiple) else {
            return Ok(());
        };

        match self.writer.try_send(Outgoing::Frame(buf)) {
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

/// Frames and encrypts a packet body, returning the bytes that should be written.
///
/// Framing happens before enqueueing so ordering matches the encryption multiple
/// that was active at the time the packet was produced, including during the init
/// handshake.
pub fn frame_packet(
    action: PacketAction,
    family: PacketFamily,
    data: Bytes,
    server_enryption_multiple: u8,
) -> Option<Bytes> {
    let packet_size = 2 + data.len();
    let length_bytes = match encode_number(packet_size as i32) {
        Ok(bytes) => bytes,
        Err(e) => {
            tracing::error!("Packet send aborted! Error encoding packet size: {}", e);
            return None;
        }
    };

    let mut buf = BytesMut::with_capacity(2 + packet_size);
    buf.put_slice(length_bytes[0..2].as_ref());
    buf.put_u8(u8::from(action));
    buf.put_u8(u8::from(family));
    buf.put(data);

    tracing::trace!("Send: {:?}", &buf[..]);

    let mut data_buf = buf.split_off(2);
    if server_enryption_multiple != 0 {
        encrypt_packet(&mut data_buf, server_enryption_multiple);
    }
    buf.unsplit(data_buf);

    Some(buf.freeze())
}

pub async fn run_reader(mut reader: ReaderHalf, tx: mpsc::Sender<IncomingFrame>) {
    loop {
        let result = match &mut reader {
            ReaderHalf::Standard(reader) => read_tcp_frame(reader).await,
            ReaderHalf::Web(reader) => read_web_frame(reader).await,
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

pub async fn run_writer(mut writer: WriterHalf, mut rx: mpsc::Receiver<Outgoing>) {
    loop {
        let Some(outgoing) = rx.recv().await else {
            break;
        };

        let buf = match outgoing {
            Outgoing::Frame(buf) => buf,
            // FIFO: everything enqueued before Close has already been written, so
            // shutting down here flushes the final packets (e.g. Message_Close).
            Outgoing::Close => break,
        };

        let result = match &mut writer {
            WriterHalf::Standard(writer) => {
                match tokio::time::timeout(WRITE_TIMEOUT, writer.write_all(&buf)).await {
                    Ok(result) => result,
                    Err(_) => Err(io::Error::new(io::ErrorKind::TimedOut, "write timed out")),
                }
            }
            WriterHalf::Web(writer) => {
                match tokio::time::timeout(WRITE_TIMEOUT, writer.send(Message::Binary(buf))).await {
                    Ok(result) => result.map_err(io::Error::other),
                    Err(_) => Err(io::Error::new(io::ErrorKind::TimedOut, "write timed out")),
                }
            }
        };

        if let Err(e) = result {
            tracing::debug!("Failed to write packet: {}", e);
            break;
        }
    }

    // Drain is complete (or writing failed) - shut down the write half so the peer
    // sees a clean close after any final packets such as Message_Close.
    match &mut writer {
        WriterHalf::Standard(writer) => {
            let _ = writer.shutdown().await;
        }
        WriterHalf::Web(writer) => {
            let _ = writer.close().await;
        }
    }
}

async fn read_tcp_frame<R>(reader: &mut R) -> io::Result<Option<Bytes>>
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

    let mut body = vec![0u8; length as usize];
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

async fn read_web_frame(reader: &mut WebReader) -> io::Result<Option<Bytes>> {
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

        let body = read_tcp_frame(&mut server).await.unwrap().unwrap();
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

        let got_first = read_tcp_frame(&mut server).await.unwrap().unwrap();
        let got_second = read_tcp_frame(&mut server).await.unwrap().unwrap();

        assert_eq!(got_first.as_ref(), first_body.as_slice());
        assert_eq!(got_second.as_ref(), second_body.as_slice());
        assert!(read_tcp_frame(&mut server).await.unwrap().is_none());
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
}
