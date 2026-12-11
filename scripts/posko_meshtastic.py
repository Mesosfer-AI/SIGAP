#!/usr/bin/env python3
"""Carry signed SIGAP-Rute road updates over a USB Meshtastic radio."""

import argparse
import base64
import binascii
import json
import os
import re
import sys
import time
from contextlib import contextmanager
from dataclasses import dataclass
from pathlib import Path
from threading import Event, Lock

from cryptography.exceptions import InvalidSignature
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec, utils


PRIVATE_APP_PORT = 256
RECEIVE_TOPIC = "meshtastic.receive.data.PRIVATE_APP"
MAX_TOKEN_BYTES = 220  # SIGAP-Rute v1 envelope cap, below the Meshtastic 233-byte payload cap.
MAX_FEED_BYTES = 2 * 1024 * 1024
MAX_FEED_EDGES = 512
MAX_TTL_SECONDS = 7 * 24 * 60 * 60
MAX_FUTURE_SECONDS = 60
MAX_SAFE_INTEGER = 2**53 - 1
BASE64URL = re.compile(r"[A-Za-z0-9_-]+")
EDGE_ID = re.compile(r"[A-Za-z0-9_.:/-]{1,48}")


@dataclass(frozen=True)
class Update:
    region: str
    graph: str
    edge: str
    sequence: int

    @property
    def target(self):
        return self.region, self.graph, self.edge


def decode_base64url(value):
    if not BASE64URL.fullmatch(value):
        raise ValueError("invalid base64url encoding")
    try:
        raw = base64.urlsafe_b64decode(value + "=" * (-len(value) % 4))
    except binascii.Error as error:
        raise ValueError("invalid base64url encoding") from error
    if base64.urlsafe_b64encode(raw).rstrip(b"=").decode("ascii") != value:
        raise ValueError("non-canonical base64url encoding")
    return raw


def load_public_key(encoded):
    try:
        key = serialization.load_der_public_key(decode_base64url(encoded))
    except ValueError as error:
        raise ValueError("expected the posko public key in SPKI DER/base64url format") from error
    if not isinstance(key, ec.EllipticCurvePublicKey) or not isinstance(key.curve, ec.SECP256R1):
        raise ValueError("expected a P-256 posko public key")
    return key


def verify_token(token, public_key, *, now=None):
    if not token.isascii() or len(token) > MAX_TOKEN_BYTES:
        raise ValueError(f"expected an ASCII signed update within {MAX_TOKEN_BYTES} bytes")
    parts = token.split(".")
    if len(parts) != 3 or parts[0] != "s1":
        raise ValueError("expected a signed SIGAP-Rute v1 update")
    payload = json.loads(decode_base64url(parts[1]).decode("utf-8"))
    signature = decode_base64url(parts[2])
    if len(signature) != 64 or not isinstance(payload, list) or len(payload) != 7:
        raise ValueError("invalid signed update envelope")
    region, graph, edge, sequence, issued, expires, closed = payload
    if region not in ("merapi", "semeru") or not isinstance(graph, str) or not isinstance(edge, str):
        raise ValueError("invalid update target")
    if len(graph) != 22 or len(decode_base64url(graph)) != 16 or not EDGE_ID.fullmatch(edge):
        raise ValueError("invalid graph or edge ID")
    if not all(
        type(number) is int and 0 < number <= MAX_SAFE_INTEGER
        for number in (sequence, issued, expires)
    ):
        raise ValueError("invalid sequence or timestamp")
    if type(closed) is not int or closed not in (0, 1) or not 1 <= expires - issued <= MAX_TTL_SECONDS:
        raise ValueError("invalid status or TTL")
    if now is not None and (issued > now + MAX_FUTURE_SECONDS or expires <= now):
        raise ValueError("update is stale or has a future timestamp")

    key = load_public_key(public_key) if isinstance(public_key, str) else public_key
    r = int.from_bytes(signature[:32], "big")
    s = int.from_bytes(signature[32:], "big")
    try:
        key.verify(
            utils.encode_dss_signature(r, s), f"s1.{parts[1]}".encode("ascii"), ec.ECDSA(hashes.SHA256())
        )
    except InvalidSignature as error:
        raise ValueError("update signature could not be verified") from error
    return Update(region, graph, edge, sequence)


@contextmanager
def lock_feed(feed):
    # Match the LAN publisher's sibling lock, across processes and operating systems.
    path = Path(f"{feed}.lock")
    for _ in range(20):
        try:
            descriptor = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
            break
        except FileExistsError:
            time.sleep(0.05)
    else:
        raise ValueError("the posko feed is locked by another publisher")
    try:
        yield
    finally:
        os.close(descriptor)
        path.unlink()


class FeedReceiver:
    def __init__(self, feed, public_key, channel):
        self.feed = Path(feed)
        self.public_key = public_key
        self.channel = channel
        self.sequences = {}
        self.lock = Lock()
        self.offset = 0
        self.identity = None

    def _remember(self, update):
        if update.target not in self.sequences and len(self.sequences) >= MAX_FEED_EDGES:
            raise ValueError("posko feed already holds the maximum number of target edges")
        self.sequences[update.target] = max(update.sequence, self.sequences.get(update.target, 0))

    def _read_appended(self, stream):
        status = os.fstat(stream.fileno())
        if status.st_size > MAX_FEED_BYTES:
            raise ValueError("posko feed is full")
        identity = status.st_dev, status.st_ino
        if identity != self.identity or status.st_size < self.offset:
            self.sequences.clear()
            self.offset = 0
            self.identity = identity

        stream.seek(self.offset)
        records = stream.read(MAX_FEED_BYTES - self.offset + 1)
        complete, newline, tail = records.rpartition(b"\n")
        for record in complete.splitlines():
            if record:
                self._remember(verify_token(record.decode("ascii"), self.public_key))
        self.offset += len(complete) + len(newline)

        if tail:
            # A power loss can leave an unterminated final line. Repair it only under the lock.
            try:
                update = verify_token(tail.decode("ascii"), self.public_key)
            except ValueError:
                stream.truncate(self.offset)
            else:
                if status.st_size >= MAX_FEED_BYTES:
                    raise ValueError("posko feed is full")
                self._remember(update)
                if stream.write(b"\n") != 1:
                    raise OSError("could not finish the last line of the posko feed")
                self.offset += len(tail) + 1
            os.fsync(stream.fileno())

    def receive(self, packet):
        if packet.get("channel", 0) != self.channel or packet.get("viaMqtt", False):
            return False
        decoded = packet.get("decoded")
        if not isinstance(decoded, dict) or decoded.get("portnum") not in ("PRIVATE_APP", PRIVATE_APP_PORT):
            return False
        raw = decoded.get("payload")
        if not isinstance(raw, bytes) or len(raw) > MAX_TOKEN_BYTES:
            return False
        try:
            update = verify_token(raw.decode("ascii"), self.public_key, now=int(time.time()))
        except ValueError:
            return False

        with self.lock, lock_feed(self.feed), self.feed.open("a+b", buffering=0) as stream:
            self._read_appended(stream)
            if update.sequence <= self.sequences.get(update.target, 0):
                return False
            if update.target not in self.sequences and len(self.sequences) >= MAX_FEED_EDGES:
                raise ValueError("posko feed already holds the maximum number of target edges")
            line = raw + b"\n"
            if self.offset + len(line) > MAX_FEED_BYTES:
                raise ValueError("posko feed is full")
            if stream.write(line) != len(line):
                raise OSError("could not append complete update to posko feed")
            os.fsync(stream.fileno())
            self.offset += len(line)
            self._remember(update)
            return True


def send_update(radio, token, public_key, channel):
    verify_token(token, public_key, now=int(time.time()))
    return radio.sendData(
        token.encode("ascii"), portNum=PRIVATE_APP_PORT, channelIndex=channel, wantAck=False, wantResponse=False
    )


def listen(port, receiver):
    from meshtastic.serial_interface import SerialInterface
    from pubsub import pub

    radio_lost = Event()

    def on_packet(packet, interface):
        try:
            if receiver.receive(packet):
                print("Stored a verified road update in the posko feed.", flush=True)
        except (OSError, ValueError) as error:
            print(f"Could not store road update: {error}", file=sys.stderr, flush=True)

    def on_disconnect(interface):
        radio_lost.set()

    lost_topic = "meshtastic.connection.lost"
    pub.subscribe(on_packet, RECEIVE_TOPIC)
    pub.subscribe(on_disconnect, lost_topic)
    try:
        with SerialInterface(devPath=port):
            print(f"Listening on Meshtastic channel {receiver.channel} and private port {PRIVATE_APP_PORT}.", flush=True)
            radio_lost.wait()
            raise RuntimeError("Meshtastic radio disconnected; restart the listener after reconnecting")
    finally:
        pub.unsubscribe(on_packet, RECEIVE_TOPIC)
        pub.unsubscribe(on_disconnect, lost_topic)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    for command in ("send", "listen"):
        subparser = commands.add_parser(command)
        subparser.add_argument(
            "--port", required=True, help="USB serial device such as COM4 or /dev/ttyUSB0"
        )
        subparser.add_argument(
            "--channel", type=int, choices=range(8), required=True, help="Configured Meshtastic channel index"
        )
        subparser.add_argument(
            "--public-key",
            default=os.environ.get("VITE_POSKO_PUBLIC_KEY"),
            help="Posko P-256 SPKI DER/base64url public key or VITE_POSKO_PUBLIC_KEY",
        )
        if command == "send":
            subparser.add_argument("--token", help="Signed posko token. When omitted, read one token from stdin")
        else:
            subparser.add_argument("--feed", type=Path, required=True, help="Destination newline-delimited feed file")

    args = parser.parse_args()
    if not args.public_key:
        parser.error("supply the trusted --public-key or set VITE_POSKO_PUBLIC_KEY")
    try:
        public_key = load_public_key(args.public_key)
        if args.command == "listen":
            listen(args.port, FeedReceiver(args.feed, public_key, args.channel))
        else:
            token = args.token
            if token is None:
                token = sys.stdin.readline(MAX_TOKEN_BYTES + 3).rstrip("\r\n")
            verify_token(token, public_key, now=int(time.time()))
            from meshtastic.serial_interface import SerialInterface

            with SerialInterface(devPath=args.port) as radio:
                send_update(radio, token, public_key, args.channel)
            print("Queued signed update on the radio. Verify reception at the destination posko.")
    except KeyboardInterrupt:
        return 0
    except ModuleNotFoundError as error:
        if error.name in ("meshtastic", "pubsub"):
            print("Install the radio client with: python -m pip install meshtastic cryptography", file=sys.stderr)
            return 1
        raise
    except (OSError, RuntimeError, ValueError) as error:
        print(f"Posko radio: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
