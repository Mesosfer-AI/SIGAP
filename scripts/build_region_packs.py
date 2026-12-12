"""Build offline PMTiles basemaps and contracted OSM road graphs for SIGAP-Rute."""

from __future__ import annotations

import argparse
from collections import Counter, deque
from dataclasses import dataclass
import gzip
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import math
import os
from pathlib import Path
import re
import shutil
import ssl
import subprocess
import sys
import tempfile
import threading
import time
from typing import Any
import urllib.error
import urllib.parse
import urllib.request
import zipfile

USER_AGENT = "SIGAP-Rute-PackBuilder/0.1"
PACK_VERSION = "2026.12.1"
MAX_SPEED_MPS = 16.7
PMTILES_CLI_VERSION = "1.31.2"
PMTILES_WIN_ZIP_URL = (
    f"https://github.com/protomaps/go-pmtiles/releases/download/"
    f"v{PMTILES_CLI_VERSION}/go-pmtiles_{PMTILES_CLI_VERSION}_Windows_x86_64.zip"
)
PROTOMAPS_BUILDS_URL = "https://build-metadata.protomaps.dev/builds.json"
PROTOMAPS_BUILD_BASE = "https://build.protomaps.com"
OVERPASS_MIRRORS = (
    "https://maps.mail.ru/osm/tools/overpass/api/interpreter",
    "https://overpass-api.de/api/interpreter",
    "https://overpass.kumi.systems/api/interpreter",
)
OVERPASS_TIMEOUT_S = 120
RESIDENTIAL_AROUND_M = 18_000
MIN_COMPONENT_NODES = 20
MAX_SHELTER_SNAP_M = 2_000.0
MIN_PMTILES_BYTES = 100 * 1024
MAX_PMTILES_BYTES = 50 * 1024 * 1024
PMTILES_MAGIC = b"PMTiles\x03"
EARTH_RADIUS_M = 6_371_000.0

SPEED_BY_HIGHWAY: dict[str, float] = {
    "trunk": 16.7,
    "trunk_link": 16.7,
    "primary": 13.9,
    "primary_link": 13.9,
    "secondary": 11.1,
    "secondary_link": 11.1,
    "tertiary": 8.3,
    "tertiary_link": 8.3,
    "unclassified": 6.9,
    "residential": 5.6,
}

BLOCKED_ACCESS_VALUES = frozenset({"private", "no"})
FORWARD_ONEWAY_VALUES = frozenset({"yes", "1", "true"})


@dataclass(frozen=True)
class ShelterSpec:
    shelter_id: str
    name: str
    lat: float
    lng: float


@dataclass(frozen=True)
class RegionSpec:
    region_id: str
    edge_prefix: str
    bbox: tuple[float, float, float, float]  # min_lng, min_lat, max_lng, max_lat
    center_lat: float
    center_lng: float
    shelters: tuple[ShelterSpec, ...]


@dataclass
class ParsedWay:
    nodes: list[int]
    highway_type: str
    speed_mps: float
    bidirectional: bool
    name: str


@dataclass
class GraphSegment:
    u: int
    v: int
    bidirectional: bool
    name: str
    highway_type: str
    speed_mps: float
    node_seq: list[int]


REGIONS: dict[str, RegionSpec] = {
    "merapi": RegionSpec(
        region_id="merapi",
        edge_prefix="mer",
        bbox=(110.10, -7.85, 110.75, -7.25),
        center_lat=-7.542,
        center_lng=110.446,
        shelters=(
            ShelterSpec("merapi-tes-pakem", "Barak Pengungsian Pakem (Sleman)", -7.6675, 110.4192),
            ShelterSpec(
                "merapi-tes-umbulharjo",
                "Barak Pengungsian Glagaharjo / Umbulharjo (Cangkringan)",
                -7.6540,
                110.4535,
            ),
            ShelterSpec(
                "merapi-tes-denggung",
                "Lapangan Denggung / Kompleks Pemda Sleman",
                -7.7165,
                110.3558,
            ),
            ShelterSpec(
                "merapi-tes-muntilan",
                "TEA Tamanagung Muntilan (Magelang)",
                -7.5818,
                110.2895,
            ),
            ShelterSpec(
                "merapi-tes-selo",
                "Barak Pengungsian Selo / Cepogo (Boyolali)",
                -7.5085,
                110.5255,
            ),
            ShelterSpec(
                "merapi-tes-turi",
                "Barak Pengungsian Girikerto / Turi (Sleman)",
                -7.6495,
                110.3765,
            ),
            ShelterSpec(
                "merapi-tes-wukirsari",
                "Barak Pengungsian Gayam / Wukirsari (Cangkringan, Sleman)",
                -7.6745,
                110.4485,
            ),
            ShelterSpec(
                "merapi-tes-tempel",
                "Barak Pengungsian Lumbungrejo / Tempel (Sleman)",
                -7.6580,
                110.3260,
            ),
            ShelterSpec(
                "merapi-tes-ngemplak",
                "Barak Pengungsian Bimomartani / Ngemplak (Sleman)",
                -7.7055,
                110.4420,
            ),
            ShelterSpec(
                "merapi-tes-dukun",
                "TEA Banyubiru / Dukun (Magelang)",
                -7.5620,
                110.3350,
            ),
            ShelterSpec(
                "merapi-tes-sawangan",
                "TEA Deyangan / Sawangan (Magelang)",
                -7.5060,
                110.3180,
            ),
            ShelterSpec(
                "merapi-tes-srumbung",
                "TEA Jumoyo / Srumbung (Magelang)",
                -7.6145,
                110.3240,
            ),
            ShelterSpec(
                "merapi-tes-musuk",
                "TPPS Musuk / Tamansari (Boyolali)",
                -7.5480,
                110.5620,
            ),
            ShelterSpec(
                "merapi-tes-kemalang",
                "TEA Dompol / Kemalang (Klaten)",
                -7.6285,
                110.5280,
            ),
            ShelterSpec(
                "merapi-tes-kebondalem",
                "TEA Kebondalem Lor / Prambanan (Klaten)",
                -7.7215,
                110.5125,
            ),
        ),
    ),
    "semeru": RegionSpec(
        region_id="semeru",
        edge_prefix="smr",
        bbox=(112.60, -8.45, 113.30, -7.80),
        center_lat=-8.108,
        center_lng=112.920,
        shelters=(
            ShelterSpec(
                "semeru-tes-candipuro",
                "Posko Pengungsian Lapangan Candipuro (Lumajang)",
                -8.1985,
                113.0630,
            ),
            ShelterSpec(
                "semeru-tes-penanggal",
                "Lapangan Penanggal (Candipuro, Lumajang)",
                -8.1650,
                113.0580,
            ),
            ShelterSpec(
                "semeru-tes-pronojiwo",
                "Posko Pengungsian Pronojiwo (Lumajang)",
                -8.2135,
                112.9410,
            ),
            ShelterSpec(
                "semeru-tes-pasirian",
                "Balai Desa & Lapangan Pasirian (Lumajang)",
                -8.2085,
                113.1180,
            ),
            ShelterSpec(
                "semeru-tes-sumberwuluh-atas",
                "Posko Sumberwuluh Atas / Senduro (Lumajang)",
                -8.0940,
                113.0950,
            ),
            ShelterSpec(
                "semeru-tes-sumbermujur",
                "Huntap & Posko Pengungsian Sumbermujur (Candipuro, Lumajang)",
                -8.1680,
                113.0285,
            ),
            ShelterSpec(
                "semeru-tes-jarit",
                "Balai Desa & Posko Jarit (Candipuro, Lumajang)",
                -8.1890,
                113.0885,
            ),
            ShelterSpec(
                "semeru-tes-oro-oro-ombo",
                "Posko Pengungsian Oro-Oro Ombo (Pronojiwo, Lumajang)",
                -8.2060,
                112.9685,
            ),
            ShelterSpec(
                "semeru-tes-tamanayu",
                "Posko Pengungsian Tamanayu / Sidomulyo (Pronojiwo, Lumajang)",
                -8.2480,
                112.9320,
            ),
            ShelterSpec(
                "semeru-tes-bades",
                "Balai Desa & Lapangan Bades (Pasirian, Lumajang)",
                -8.2425,
                113.1050,
            ),
            ShelterSpec(
                "semeru-tes-pasrujambe",
                "Posko Pengungsian Pasrujambe (Lumajang)",
                -8.1220,
                113.0680,
            ),
            ShelterSpec(
                "semeru-tes-senduro",
                "Alun-Alun & Posko Kecamatan Senduro (Lumajang)",
                -8.0815,
                113.1360,
            ),
            ShelterSpec(
                "semeru-tes-tempeh",
                "Lapangan & Posko Kecamatan Tempeh (Lumajang)",
                -8.1915,
                113.1755,
            ),
            ShelterSpec(
                "semeru-tes-ampelgading",
                "Posko Pengungsian Kecamatan Ampelgading (Malang)",
                -8.2155,
                112.8680,
            ),
            ShelterSpec(
                "semeru-tes-dampit",
                "Posko & Lapangan Dampit (Malang)",
                -8.2110,
                112.7520,
            ),
        ),
    ),
}


def build_ssl_context() -> ssl.SSLContext:
    cafile = os.environ.get("SSL_CERT_FILE")
    if cafile and Path(cafile).is_file():
        return ssl.create_default_context(cafile=cafile)
    return ssl.create_default_context()


def build_url_opener(ssl_ctx: ssl.SSLContext) -> urllib.request.OpenerDirector:
    return urllib.request.build_opener(
        urllib.request.ProxyHandler(),
        urllib.request.HTTPSHandler(context=ssl_ctx),
    )


def fetch_bytes(
    opener: urllib.request.OpenerDirector,
    url: str,
    *,
    data: bytes | None = None,
    headers: dict[str, str] | None = None,
    timeout: int = 60,
) -> bytes:
    req_headers = {"User-Agent": USER_AGENT}
    if headers:
        req_headers.update(headers)
    req = urllib.request.Request(url, data=data, headers=req_headers)
    with opener.open(req, timeout=timeout) as resp:
        raw = resp.read()
        if resp.headers.get("Content-Encoding", "").lower() == "gzip":
            return gzip.decompress(raw)
        return raw


def ensure_pmtiles_cli(opener: urllib.request.OpenerDirector) -> Path:
    found = shutil.which("pmtiles")
    if found:
        return Path(found)

    cache_dir = Path(tempfile.gettempdir()) / "sigap-pmtiles-cli"
    exe_path = cache_dir / "pmtiles.exe"
    if exe_path.is_file():
        return exe_path

    cache_dir.mkdir(parents=True, exist_ok=True)
    zip_path = cache_dir / f"go-pmtiles_{PMTILES_CLI_VERSION}.zip.tmp"
    exe_tmp = cache_dir / "pmtiles.exe.tmp"
    print(f"[pmtiles] downloading go-pmtiles v{PMTILES_CLI_VERSION} -> {exe_path}")
    try:
        zip_bytes = fetch_bytes(opener, PMTILES_WIN_ZIP_URL, timeout=120)
        zip_path.write_bytes(zip_bytes)
        with zipfile.ZipFile(zip_path) as archive:
            target = next(
                (
                    info
                    for info in archive.infolist()
                    if Path(info.filename).name.lower() == "pmtiles.exe"
                ),
                None,
            )
            if target is None:
                raise RuntimeError("pmtiles.exe not found inside go-pmtiles release archive")
            exe_tmp.write_bytes(archive.read(target))
        os.replace(exe_tmp, exe_path)
    finally:
        zip_path.unlink(missing_ok=True)
        exe_tmp.unlink(missing_ok=True)

    return exe_path


def resolve_latest_protomaps_key(opener: urllib.request.OpenerDirector) -> str:
    payload = json.loads(fetch_bytes(opener, PROTOMAPS_BUILDS_URL, timeout=60))
    if not isinstance(payload, list) or not payload:
        raise RuntimeError("Protomaps builds.json returned an empty or invalid list")
    key = payload[-1].get("key")
    if not isinstance(key, str) or not key.endswith(".pmtiles"):
        raise RuntimeError(f"Unexpected Protomaps build key: {key!r}")
    return key


class ProtomapsRelayServer:
    """Local HTTP/1.1 relay forwarding Range GET/HEAD requests over Python's TLS/proxy stack."""

    def __init__(self, opener: urllib.request.OpenerDirector, build_key: str) -> None:
        self._opener = opener
        self._allowed_path = f"/{build_key}"
        self._upstream_url = f"{PROTOMAPS_BUILD_BASE}/{build_key}"
        self._server: ThreadingHTTPServer | None = None
        self._thread: threading.Thread | None = None

    def __enter__(self) -> str:
        opener = self._opener
        allowed_path = self._allowed_path
        upstream_url = self._upstream_url

        class RelayHandler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, format: str, *args: Any) -> None:
                return

            def do_HEAD(self) -> None:
                self._forward("HEAD")

            def do_GET(self) -> None:
                self._forward("GET")

            def _forward(self, method: str) -> None:
                if self.path != allowed_path:
                    self.send_response(404)
                    self.send_header("Content-Length", "0")
                    self.send_header("Connection", "close")
                    self.end_headers()
                    return

                req_headers = {
                    "User-Agent": USER_AGENT,
                    "Accept-Encoding": "identity",
                }
                for hdr in ("Range", "If-Range", "If-None-Match"):
                    val = self.headers.get(hdr)
                    if val:
                        req_headers[hdr] = val

                last_err: Exception | None = None
                for attempt in range(3):
                    req = urllib.request.Request(
                        upstream_url, headers=req_headers, method=method
                    )
                    try:
                        with opener.open(req, timeout=60) as resp:
                            self._relay_response(resp.status, resp.headers, resp, method)
                            return
                    except urllib.error.HTTPError as err:
                        if err.code in (502, 503, 504) and attempt < 2:
                            err.close()
                            time.sleep(0.5 * (attempt + 1))
                            last_err = err
                            continue
                        try:
                            self._relay_response(err.code, err.headers, err, method)
                        finally:
                            err.close()
                        return
                    except (urllib.error.URLError, TimeoutError, OSError) as err:
                        last_err = err
                        if attempt < 2:
                            time.sleep(0.5 * (attempt + 1))

                msg = f"upstream error: {last_err}".encode("utf-8")
                self.send_response(502)
                self.send_header("Content-Length", str(len(msg)))
                self.send_header("Connection", "close")
                self.end_headers()
                if method == "GET":
                    self.wfile.write(msg)

            def _relay_response(
                self, status: int, headers: Any, stream: Any, method: str
            ) -> None:
                body = b""
                content_length = headers.get("Content-Length")
                if method == "GET" and content_length is None:
                    body = stream.read()
                    content_length = str(len(body))

                self.send_response(status)
                for hdr in (
                    "Content-Type",
                    "Content-Range",
                    "Accept-Ranges",
                    "ETag",
                    "Last-Modified",
                ):
                    val = headers.get(hdr)
                    if val:
                        self.send_header(hdr, val)
                if content_length is not None:
                    self.send_header("Content-Length", content_length)
                self.send_header("Connection", "close")
                self.end_headers()

                if method != "GET":
                    return
                try:
                    if body:
                        self.wfile.write(body)
                    else:
                        shutil.copyfileobj(stream, self.wfile, length=65_536)
                except (BrokenPipeError, ConnectionResetError):
                    return

        self._server = ThreadingHTTPServer(("127.0.0.1", 0), RelayHandler)
        self._server.daemon_threads = True
        port = self._server.server_address[1]
        self._thread = threading.Thread(target=self._server.serve_forever, daemon=True)
        self._thread.start()
        return f"http://127.0.0.1:{port}{allowed_path}"

    def __exit__(self, exc_type: Any, exc: Any, tb: Any) -> None:
        if self._server is not None:
            self._server.shutdown()
            self._server.server_close()
        if self._thread is not None:
            self._thread.join(timeout=5)


def subprocess_env_no_proxy() -> dict[str, str]:
    env = os.environ.copy()
    for key in ("HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "https_proxy", "ALL_PROXY", "all_proxy"):
        env.pop(key, None)
    env["NO_PROXY"] = "127.0.0.1,localhost"
    env["no_proxy"] = "127.0.0.1,localhost"
    return env


def verify_pmtiles(pmtiles_exe: Path, archive_path: Path) -> tuple[int, str]:
    size = archive_path.stat().st_size
    if not (MIN_PMTILES_BYTES < size < MAX_PMTILES_BYTES):
        raise RuntimeError(
            f"{archive_path.name} size {size} bytes out of expected range "
            f"({MIN_PMTILES_BYTES}..{MAX_PMTILES_BYTES})"
        )
    with archive_path.open("rb") as fh:
        magic = fh.read(len(PMTILES_MAGIC))
    if magic != PMTILES_MAGIC:
        raise RuntimeError(f"{archive_path.name} invalid magic bytes: {magic!r}")

    proc = subprocess.run(
        [str(pmtiles_exe), "show", str(archive_path)],
        capture_output=True,
        text=True,
        check=False,
        env=subprocess_env_no_proxy(),
    )
    if proc.returncode != 0:
        raise RuntimeError(
            f"pmtiles show failed for {archive_path.name}: {proc.stderr.strip()}"
        )
    return size, proc.stdout.strip()


def extract_pmtiles_region(
    pmtiles_exe: Path,
    source_url: str,
    region: RegionSpec,
    output_dir: Path,
    maxzoom: int,
) -> tuple[int, str]:
    out_path = output_dir / f"{region.region_id}.pmtiles"
    tmp_path = output_dir / f".{region.region_id}.tmp.pmtiles"
    tmp_path.unlink(missing_ok=True)
    min_lng, min_lat, max_lng, max_lat = region.bbox
    bbox_arg = f"--bbox={min_lng},{min_lat},{max_lng},{max_lat}"

    cmd = [
        str(pmtiles_exe),
        "extract",
        source_url,
        str(tmp_path),
        bbox_arg,
        f"--maxzoom={maxzoom}",
    ]
    print(f"[pmtiles:{region.region_id}] extracting {bbox_arg} maxzoom={maxzoom}")
    try:
        proc = subprocess.run(
            cmd,
            capture_output=True,
            text=True,
            check=False,
            env=subprocess_env_no_proxy(),
        )
        if proc.returncode != 0:
            raise RuntimeError(
                f"pmtiles extract failed for {region.region_id} (exit {proc.returncode}): "
                f"{proc.stderr.strip() or proc.stdout.strip()}"
            )
        verify_pmtiles(pmtiles_exe, tmp_path)
        os.replace(tmp_path, out_path)
    finally:
        tmp_path.unlink(missing_ok=True)

    return verify_pmtiles(pmtiles_exe, out_path)


def haversine_m(lat1: float, lng1: float, lat2: float, lng2: float) -> float:
    phi1 = math.radians(lat1)
    phi2 = math.radians(lat2)
    dphi = math.radians(lat2 - lat1)
    dlambda = math.radians(lng2 - lng1)
    sin_dphi = math.sin(dphi * 0.5)
    sin_dlambda = math.sin(dlambda * 0.5)
    a = sin_dphi * sin_dphi + math.cos(phi1) * math.cos(phi2) * sin_dlambda * sin_dlambda
    return 2.0 * EARTH_RADIUS_M * math.asin(min(1.0, math.sqrt(a)))


def polyline_length_m(coords: list[list[float]]) -> float:
    total = 0.0
    for idx in range(len(coords) - 1):
        lng1, lat1 = coords[idx]
        lng2, lat2 = coords[idx + 1]
        total += haversine_m(lat1, lng1, lat2, lng2)
    return round(max(total, 1.0), 1)


def fetch_overpass_osm(
    opener: urllib.request.OpenerDirector, region: RegionSpec
) -> dict[str, Any]:
    query_timeout = int(os.environ.get("SIGAP_OVERPASS_TIMEOUT_SECONDS", str(OVERPASS_TIMEOUT_S)))
    if not 20 <= query_timeout <= OVERPASS_TIMEOUT_S:
        raise ValueError("SIGAP_OVERPASS_TIMEOUT_SECONDS must be between 20 and 120")
    min_lng, min_lat, max_lng, max_lat = region.bbox
    query = (
        f"[out:json][timeout:{query_timeout}];\n"
        "(\n"
        '  way["highway"~"^(trunk|trunk_link|primary|primary_link|secondary|secondary_link|'
        f'tertiary|tertiary_link|unclassified)$"]({min_lat},{min_lng},{max_lat},{max_lng});\n'
        f'  way["highway"="residential"](around:{RESIDENTIAL_AROUND_M},'
        f"{region.center_lat},{region.center_lng});\n"
        ");\n"
        "out body qt;\n"
        ">;\n"
        "out skel qt;\n"
    )
    body = urllib.parse.urlencode({"data": query}).encode("utf-8")
    headers = {
        "Content-Type": "application/x-www-form-urlencoded; charset=utf-8",
        "Accept-Encoding": "gzip",
    }

    errors: list[str] = []
    for mirror in OVERPASS_MIRRORS:
        print(f"[osm:{region.region_id}] querying {mirror}")
        try:
            raw = fetch_bytes(
                opener,
                mirror,
                data=body,
                headers=headers,
                timeout=query_timeout + 20,
            )
            payload = json.loads(raw)
            elements = payload.get("elements")
            if isinstance(elements, list) and elements and not payload.get("remark"):
                print(f"[osm:{region.region_id}] received {len(elements)} elements from {mirror}")
                return payload
            remark = payload.get("remark", "empty elements list")
            errors.append(f"{mirror}: {remark}")
        except (urllib.error.URLError, TimeoutError, OSError, json.JSONDecodeError) as err:
            errors.append(f"{mirror}: {err}")

    raise RuntimeError(
        f"All Overpass mirrors failed for {region.region_id}: {'; '.join(errors)}"
    )


def parse_osm_elements(
    payload: dict[str, Any],
) -> tuple[dict[int, tuple[float, float]], list[ParsedWay]]:
    osm_nodes: dict[int, tuple[float, float]] = {}
    raw_ways: list[dict[str, Any]] = []

    for element in payload.get("elements", []):
        el_type = element.get("type")
        if el_type == "node":
            nid = element.get("id")
            lat = element.get("lat")
            lon = element.get("lon")
            if isinstance(nid, int) and isinstance(lat, (int, float)) and isinstance(lon, (int, float)):
                if math.isfinite(lat) and math.isfinite(lon):
                    osm_nodes[nid] = (float(lat), float(lon))
        elif el_type == "way":
            raw_ways.append(element)

    ways: list[ParsedWay] = []
    for way in raw_ways:
        tags = way.get("tags") or {}
        if str(tags.get("access", "")).strip().lower() in BLOCKED_ACCESS_VALUES:
            continue
        highway = str(tags.get("highway", "")).strip()
        speed_mps = SPEED_BY_HIGHWAY.get(highway)
        if speed_mps is None:
            continue

        filtered_nodes: list[int] = []
        for nid in way.get("nodes", []):
            if nid in osm_nodes and (not filtered_nodes or filtered_nodes[-1] != nid):
                filtered_nodes.append(nid)
        if len(filtered_nodes) < 2:
            continue

        oneway = str(tags.get("oneway", "")).strip().lower()
        junction = str(tags.get("junction", "")).strip().lower()
        if oneway == "-1":
            bidirectional = False
            filtered_nodes.reverse()
        elif oneway in FORWARD_ONEWAY_VALUES or junction == "roundabout":
            bidirectional = False
        else:
            bidirectional = True

        name = str(tags.get("name") or tags.get("ref") or "").strip()
        ways.append(
            ParsedWay(
                nodes=filtered_nodes,
                highway_type=highway,
                speed_mps=speed_mps,
                bidirectional=bidirectional,
                name=name,
            )
        )

    return osm_nodes, ways


def split_ways_at_intersections(ways: list[ParsedWay]) -> list[GraphSegment]:
    ref_count: Counter[int] = Counter()
    for way in ways:
        for nid in way.nodes:
            ref_count[nid] += 1

    segments: list[GraphSegment] = []
    for way in ways:
        nodes = way.nodes
        start_idx = 0
        last_idx = len(nodes) - 1
        for idx in range(1, len(nodes)):
            if idx == last_idx or ref_count[nodes[idx]] >= 2:
                seq = nodes[start_idx : idx + 1]
                if seq[0] != seq[-1]:
                    segments.append(
                        GraphSegment(
                            u=seq[0],
                            v=seq[-1],
                            bidirectional=way.bidirectional,
                            name=way.name,
                            highway_type=way.highway_type,
                            speed_mps=way.speed_mps,
                            node_seq=seq,
                        )
                    )
                start_idx = idx
    return segments


def _try_merge_segments(
    v: int, s1: GraphSegment, s2: GraphSegment
) -> GraphSegment | None:
    if (
        s1.highway_type != s2.highway_type
        or s1.name != s2.name
        or s1.bidirectional != s2.bidirectional
        or s1.speed_mps != s2.speed_mps
    ):
        return None

    if s1.bidirectional:
        if s1.v == v:
            u, seq1 = s1.u, s1.node_seq
        else:
            u, seq1 = s1.v, list(reversed(s1.node_seq))
        if s2.u == v:
            w, seq2 = s2.v, s2.node_seq
        else:
            w, seq2 = s2.u, list(reversed(s2.node_seq))
    else:
        if s1.v == v and s2.u == v:
            u, w, seq1, seq2 = s1.u, s2.v, s1.node_seq, s2.node_seq
        elif s2.v == v and s1.u == v:
            u, w, seq1, seq2 = s2.u, s1.v, s2.node_seq, s1.node_seq
        else:
            return None

    if u == w:
        return None

    return GraphSegment(
        u=u,
        v=w,
        bidirectional=s1.bidirectional,
        name=s1.name,
        highway_type=s1.highway_type,
        speed_mps=s1.speed_mps,
        node_seq=seq1[:-1] + seq2,
    )


def contract_degree_two_nodes(segments: list[GraphSegment]) -> list[GraphSegment]:
    edges: dict[int, GraphSegment] = {}
    incident: dict[int, list[int]] = {}
    next_eid = 0

    for seg in segments:
        edges[next_eid] = seg
        incident.setdefault(seg.u, []).append(next_eid)
        incident.setdefault(seg.v, []).append(next_eid)
        next_eid += 1

    queue = deque(nid for nid, eids in incident.items() if len(eids) == 2)
    in_queue = set(queue)

    while queue:
        v = queue.popleft()
        in_queue.discard(v)
        eids = incident.get(v)
        if not eids or len(eids) != 2:
            continue

        e1_id, e2_id = eids
        if e1_id == e2_id:
            continue
        merged = _try_merge_segments(v, edges[e1_id], edges[e2_id])
        if merged is None:
            continue

        del edges[e1_id]
        del edges[e2_id]
        del incident[v]

        edges[next_eid] = merged
        incident[merged.u].remove(e1_id if e1_id in incident[merged.u] else e2_id)
        incident[merged.u].append(next_eid)
        incident[merged.v].remove(e2_id if e2_id in incident[merged.v] else e1_id)
        incident[merged.v].append(next_eid)
        next_eid += 1

        for endpoint in (merged.u, merged.v):
            if len(incident[endpoint]) == 2 and endpoint not in in_queue:
                queue.append(endpoint)
                in_queue.add(endpoint)

    return list(edges.values())


def filter_connected_components(
    segments: list[GraphSegment], min_nodes: int
) -> tuple[list[GraphSegment], set[int], set[int], list[int]]:
    adj: dict[int, list[int]] = {}
    for seg in segments:
        adj.setdefault(seg.u, []).append(seg.v)
        adj.setdefault(seg.v, []).append(seg.u)

    visited: set[int] = set()
    components: list[set[int]] = []

    for start in adj:
        if start in visited:
            continue
        comp: set[int] = {start}
        visited.add(start)
        stack = [start]
        while stack:
            curr = stack.pop()
            for nxt in adj[curr]:
                if nxt not in visited:
                    visited.add(nxt)
                    comp.add(nxt)
                    stack.append(nxt)
        components.append(comp)

    components.sort(key=len, reverse=True)
    kept_components = [comp for comp in components if len(comp) >= min_nodes]
    if not kept_components:
        raise RuntimeError(f"No connected components found with >= {min_nodes} nodes")

    kept_nodes: set[int] = set().union(*kept_components)
    largest_component = kept_components[0]
    kept_segments = [
        seg for seg in segments if seg.u in kept_nodes and seg.v in kept_nodes
    ]
    kept_sizes = [len(comp) for comp in kept_components]
    return kept_segments, kept_nodes, largest_component, kept_sizes


def snap_shelters(
    shelters: tuple[ShelterSpec, ...],
    nodes: list[dict[str, Any]],
    primary_node_ids: set[int],
) -> list[tuple[str, int, float]]:
    primary_nodes = [n for n in nodes if n["id"] in primary_node_ids]
    used_node_ids: set[int] = set()
    snapped: list[tuple[str, int, float]] = []

    for shelter in shelters:
        best_node: dict[str, Any] | None = None
        best_dist = float("inf")
        for candidate in primary_nodes:
            if candidate["id"] in used_node_ids:
                continue
            dist = haversine_m(shelter.lat, shelter.lng, candidate["lat"], candidate["lng"])
            if dist < best_dist:
                best_dist = dist
                best_node = candidate

        if best_node is None:
            raise RuntimeError(f"Unable to snap shelter {shelter.shelter_id} to any graph node")

        used_node_ids.add(best_node["id"])
        best_node["shelter_id"] = shelter.shelter_id
        best_node["label"] = shelter.name
        snapped.append((shelter.shelter_id, best_node["id"], best_dist))

    return snapped


def validate_graph(
    region: RegionSpec,
    graph: dict[str, Any],
    snapped: list[tuple[str, int, float]],
) -> None:
    nodes = graph["nodes"]
    edges = graph["edges"]
    if not nodes or not edges:
        raise RuntimeError(f"{region.region_id} graph is empty")

    node_by_id: dict[int, dict[str, Any]] = {}
    for idx, node in enumerate(nodes, start=1):
        if node["id"] != idx:
            raise RuntimeError(f"Non-sequential node id {node['id']} != {idx}")
        if not (math.isfinite(node["lat"]) and math.isfinite(node["lng"])):
            raise RuntimeError(f"Non-finite coordinates on node {node['id']}")
        node_by_id[node["id"]] = node

    expected_shelters = {s.shelter_id for s in region.shelters}
    found_shelters = {n["shelter_id"] for n in nodes if n["shelter_id"] is not None}
    if found_shelters != expected_shelters:
        missing = sorted(expected_shelters - found_shelters)
        raise RuntimeError(f"{region.region_id} missing shelters in graph: {missing}")

    for shelter_id, node_id, dist_m in snapped:
        if dist_m >= MAX_SHELTER_SNAP_M:
            raise RuntimeError(
                f"{region.region_id} shelter {shelter_id} snapped to node {node_id} "
                f"at {dist_m:.1f} m (>= {MAX_SHELTER_SNAP_M:.0f} m limit)"
            )

    for edge in edges:
        from_node = node_by_id.get(edge["from"])
        to_node = node_by_id.get(edge["to"])
        if from_node is None or to_node is None:
            raise RuntimeError(f"Edge {edge['id']} references unknown endpoint")
        if edge["from"] == edge["to"]:
            raise RuntimeError(f"Edge {edge['id']} is a self-loop")
        coords = edge["coordinates"]
        if len(coords) < 2:
            raise RuntimeError(f"Edge {edge['id']} has fewer than 2 coordinates")
        for pair in coords:
            if len(pair) != 2 or not (math.isfinite(pair[0]) and math.isfinite(pair[1])):
                raise RuntimeError(f"Edge {edge['id']} has invalid coordinate {pair!r}")
        if coords[0] != [from_node["lng"], from_node["lat"]]:
            raise RuntimeError(f"Edge {edge['id']} start coordinate mismatches from node")
        if coords[-1] != [to_node["lng"], to_node["lat"]]:
            raise RuntimeError(f"Edge {edge['id']} end coordinate mismatches to node")
        if not (math.isfinite(edge["length_m"]) and edge["length_m"] > 0):
            raise RuntimeError(f"Edge {edge['id']} invalid length_m: {edge['length_m']}")
        if not (math.isfinite(edge["speed_mps"]) and edge["speed_mps"] > 0):
            raise RuntimeError(f"Edge {edge['id']} invalid speed_mps: {edge['speed_mps']}")
        if not isinstance(edge["bidirectional"], bool):
            raise RuntimeError(f"Edge {edge['id']} invalid bidirectional flag")


def build_region_graph(
    opener: urllib.request.OpenerDirector, region: RegionSpec, output_dir: Path
) -> dict[str, Any]:
    payload = fetch_overpass_osm(opener, region)
    osm_nodes, ways = parse_osm_elements(payload)
    raw_segments = split_ways_at_intersections(ways)
    contracted = contract_degree_two_nodes(raw_segments)
    kept_segments, kept_osm_nodes, largest_comp, comp_sizes = filter_connected_components(
        contracted, MIN_COMPONENT_NODES
    )

    sorted_osm_ids = sorted(kept_osm_nodes)
    osm_to_seq = {osm_id: idx for idx, osm_id in enumerate(sorted_osm_ids, start=1)}
    primary_seq_ids = {osm_to_seq[osm_id] for osm_id in largest_comp}

    nodes: list[dict[str, Any]] = []
    for osm_id in sorted_osm_ids:
        lat, lng = osm_nodes[osm_id]
        nodes.append(
            {
                "id": osm_to_seq[osm_id],
                "lat": round(lat, 6),
                "lng": round(lng, 6),
                "label": "",
                "shelter_id": None,
            }
        )

    snapped = snap_shelters(region.shelters, nodes, primary_seq_ids)

    raw_edges: list[dict[str, Any]] = []
    for seg in kept_segments:
        coords = [
            [round(osm_nodes[nid][1], 6), round(osm_nodes[nid][0], 6)]
            for nid in seg.node_seq
        ]
        raw_edges.append(
            {
                "from": osm_to_seq[seg.u],
                "to": osm_to_seq[seg.v],
                "bidirectional": seg.bidirectional,
                "name": seg.name,
                "highway_type": seg.highway_type,
                "length_m": polyline_length_m(coords),
                "speed_mps": seg.speed_mps,
                "coordinates": coords,
            }
        )

    raw_edges.sort(
        key=lambda e: (e["from"], e["to"], e["highway_type"], e["name"], e["length_m"])
    )
    edges = [
        {"id": f"{region.edge_prefix}-e{idx:05d}", **edge}
        for idx, edge in enumerate(raw_edges, start=1)
    ]

    graph = {
        "region_id": region.region_id,
        "version": PACK_VERSION,
        "max_speed_mps": MAX_SPEED_MPS,
        "nodes": nodes,
        "edges": edges,
    }
    validate_graph(region, graph, snapped)

    out_path = output_dir / f"{region.region_id}.graph.json"
    tmp_path = output_dir / f".{region.region_id}.graph.json.tmp"
    encoded = json.dumps(graph, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    try:
        tmp_path.write_bytes(encoded)
        os.replace(tmp_path, out_path)
    finally:
        tmp_path.unlink(missing_ok=True)

    max_snap = max(snapped, key=lambda item: item[2], default=None)
    return {
        "path": out_path,
        "bytes": len(encoded),
        "ways": len(ways),
        "raw_segments": len(raw_segments),
        "nodes": len(nodes),
        "edges": len(edges),
        "components": comp_sizes,
        "shelters_snapped": len(snapped),
        "shelters_total": len(region.shelters),
        "max_snap_shelter": max_snap[0] if max_snap else None,
        "max_snap_m": max_snap[2] if max_snap else None,
    }


def parse_args(argv: list[str]) -> argparse.Namespace:
    default_out = Path(__file__).resolve().parent.parent / "backend" / "data" / "packs"
    parser = argparse.ArgumentParser(
        description="Generate offline PMTiles basemaps and OSM road graphs for SIGAP-Rute."
    )
    parser.add_argument(
        "--regions",
        nargs="+",
        default=["merapi", "semeru"],
        help="Region IDs to build, or 'all' for every loaded definition (default: merapi semeru).",
    )
    parser.add_argument("--definitions", type=Path, help="Directory of additional *.region.json definitions.")
    parser.add_argument(
        "--output-dir",
        type=Path,
        default=default_out,
        help=f"Output pack directory (default: {default_out}).",
    )
    parser.add_argument(
        "--maxzoom",
        type=int,
        default=14,
        help="Maximum zoom level for PMTiles extraction (default: 14).",
    )
    parser.add_argument(
        "--skip-pmtiles",
        action="store_true",
        help="Skip PMTiles extraction.",
    )
    parser.add_argument(
        "--skip-graphs",
        action="store_true",
        help="Skip Overpass OSM road graph generation.",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(sys.argv[1:] if argv is None else argv)
    regions = dict(REGIONS)
    if args.definitions:
        if not args.definitions.is_dir():
            raise SystemExit(f"Region definition directory is missing: {args.definitions}")
        for path in sorted(args.definitions.glob("*.region.json")):
            data = json.loads(path.read_text(encoding="utf-8"))
            region_id = data["region_id"]
            if not re.fullmatch(r"[a-z0-9-]{1,64}", region_id) or path.name != f"{region_id}.region.json":
                raise SystemExit(f"Invalid region ID in {path.name}")
            if region_id in regions:
                raise SystemExit(f"Duplicate region definition: {region_id}")
            west, south, east, north = bbox = tuple(map(float, data["bbox"]))
            lat, lng = float(data["center_lat"]), float(data["center_lng"])
            if not (94.5 <= west <= lng <= east <= 141.5 and -11.5 <= south <= lat <= north <= 6.5
                    and west < east and south < north):
                raise SystemExit(f"Invalid bounds or summit coordinate in {path.name}")
            regions[region_id] = RegionSpec(region_id, region_id, bbox, lat, lng, ())

    if args.regions == ["all"]:
        args.regions = sorted(regions)
    unknown = set(args.regions) - regions.keys()
    if unknown:
        raise SystemExit(f"Unknown region IDs: {', '.join(sorted(unknown))}")
    args.output_dir.mkdir(parents=True, exist_ok=True)

    ssl_ctx = build_ssl_context()
    opener = build_url_opener(ssl_ctx)

    pmtiles_results: dict[str, tuple[int, str]] = {}
    graph_results: dict[str, dict[str, Any]] = {}

    if not args.skip_pmtiles:
        pmtiles_exe = ensure_pmtiles_cli(opener)
        build_key = resolve_latest_protomaps_key(opener)
        print(f"[pmtiles] using Protomaps build {build_key} via {pmtiles_exe}")
        with ProtomapsRelayServer(opener, build_key) as local_url:
            for region_id in args.regions:
                region = regions[region_id]
                pmtiles_results[region_id] = extract_pmtiles_region(
                    pmtiles_exe, local_url, region, args.output_dir, args.maxzoom
                )

    if not args.skip_graphs:
        for region_id in args.regions:
            region = regions[region_id]
            graph_results[region_id] = build_region_graph(opener, region, args.output_dir)

    print("\nBuild Summary")
    for region_id in args.regions:
        if region_id in pmtiles_results:
            size, show_out = pmtiles_results[region_id]
            mb = size / (1024 * 1024)
            print(f"\n[{region_id}.pmtiles] {size:,} bytes ({mb:.2f} MB)")
            for line in show_out.splitlines():
                print(f"  {line}")
        if region_id in graph_results:
            info = graph_results[region_id]
            mb = info["bytes"] / (1024 * 1024)
            print(
                f"\n[{region_id}.graph.json] {info['bytes']:,} bytes ({mb:.2f} MB) | "
                f"ways={info['ways']:,} -> segments={info['raw_segments']:,} -> "
                f"nodes={info['nodes']:,}, edges={info['edges']:,} | "
                f"components={info['components'][:5]} (total {len(info['components'])})"
            )
            if info["max_snap_m"] is not None:
                print(f"  shelters={info['shelters_snapped']}/{info['shelters_total']} "
                      f"(max snap {info['max_snap_m']:.1f} m at {info['max_snap_shelter']})")

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
