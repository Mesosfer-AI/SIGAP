import base64
import json
import tempfile
import time
import unittest
from pathlib import Path
from unittest.mock import Mock

from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec, utils

from posko_meshtastic import FeedReceiver, MAX_TOKEN_BYTES, send_update, verify_token


def encode(value):
    return base64.urlsafe_b64encode(value).rstrip(b"=").decode("ascii")


class PoskoMeshtasticTest(unittest.TestCase):
    def setUp(self):
        self.signer = ec.generate_private_key(ec.SECP256R1())
        self.public_key = self.signer.public_key()
        self.now = int(time.time())
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.feed = Path(temporary.name) / "updates.txt"

    def token(self, sequence=1, closed=1, expires_at=None, signer=None):
        payload = [
            "merapi",
            encode(bytes(range(16))),
            "way:123-4",
            sequence,
            self.now - 60,
            expires_at if expires_at is not None else self.now + 600,
            closed,
        ]
        header = "s1." + encode(json.dumps(payload, separators=(",", ":")).encode())
        signature_der = (signer or self.signer).sign(header.encode(), ec.ECDSA(hashes.SHA256()))
        r, s = utils.decode_dss_signature(signature_der)
        signature = encode(r.to_bytes(32, "big") + s.to_bytes(32, "big"))
        return header + "." + signature

    def test_sends_token_on_private_application_port(self):
        radio = Mock()
        token = self.token()

        send_update(radio, token, self.public_key, channel=1)

        radio.sendData.assert_called_once_with(
            token.encode("ascii"), portNum=256, channelIndex=1, wantAck=False, wantResponse=False
        )

    def test_ignores_wrong_channel_and_port_and_rejects_stale_sequence_after_restart(self):
        receiver = FeedReceiver(self.feed, self.public_key, channel=1)
        close = self.token(sequence=1)
        reopen = self.token(sequence=2, closed=0)

        def packet(token, channel=1, port="PRIVATE_APP"):
            return {"channel": channel, "decoded": {"portnum": port, "payload": token.encode()}}

        self.assertFalse(receiver.receive(packet(close, channel=0)))
        self.assertFalse(receiver.receive(packet(close, port="TEXT_MESSAGE_APP")))
        self.assertFalse(receiver.receive({**packet(close), "viaMqtt": True}))
        self.assertTrue(receiver.receive(packet(reopen)))
        self.assertFalse(receiver.receive(packet(reopen)))
        receiver = FeedReceiver(self.feed, self.public_key, channel=1)
        self.assertFalse(receiver.receive(packet(close)))
        self.assertEqual(self.feed.read_bytes(), reopen.encode() + b"\n")

    def test_recovers_feed_with_an_incomplete_last_line(self):
        old = self.token(sequence=1).encode()
        update = self.token(sequence=2, closed=0).encode()
        self.feed.write_bytes(old + b"\ns1.partial")
        receiver = FeedReceiver(self.feed, self.public_key, channel=0)

        self.assertTrue(receiver.receive({"decoded": {"portnum": 256, "payload": update}}))
        self.assertEqual(self.feed.read_bytes(), old + b"\n" + update + b"\n")

    def test_respects_a_newer_sequence_written_by_the_local_operator(self):
        def packet(sequence):
            return {"decoded": {"portnum": 256, "payload": self.token(sequence).encode()}}

        receiver = FeedReceiver(self.feed, self.public_key, channel=0)
        self.assertTrue(receiver.receive(packet(1)))
        newer = self.token(3, closed=0).encode()
        with self.feed.open("ab") as stream:
            stream.write(newer + b"\n")

        self.assertFalse(receiver.receive(packet(2)))
        self.assertEqual(self.feed.read_bytes().splitlines()[-1], newer)

    def test_rejects_unsigned_expired_or_oversized_packets_before_they_reach_feed(self):
        receiver = FeedReceiver(self.feed, self.public_key, channel=0)
        untrusted = ec.generate_private_key(ec.SECP256R1())
        payloads = [
            self.token(signer=untrusted).encode(),
            self.token(expires_at=self.now - 1).encode(),
            b"x" * (MAX_TOKEN_BYTES + 1),
        ]
        for payload in payloads:
            with self.subTest(length=len(payload)):
                self.assertFalse(receiver.receive({"decoded": {"portnum": 256, "payload": payload}}))
        self.assertFalse(self.feed.exists())

    def test_checks_exact_signed_header_in_p1363_wire_format(self):
        token = self.token()
        key = encode(self.public_key.public_bytes(
            serialization.Encoding.DER, serialization.PublicFormat.SubjectPublicKeyInfo
        ))
        self.assertEqual(verify_token(token, key, now=self.now).edge, "way:123-4")
        prefix, payload, signature = token.split(".")
        tampered = prefix + "." + ("B" if payload[0] != "B" else "C") + payload[1:] + "." + signature
        with self.assertRaises(ValueError):
            verify_token(tampered, key, now=self.now)


if __name__ == "__main__":
    unittest.main()
