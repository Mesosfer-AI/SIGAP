"""Stage a PVMBG KRB vector and region definition from the live SIGAP-Rute catalog."""

import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import io
import json
import re
from urllib.error import HTTPError, URLError
from pathlib import Path, PurePosixPath
from urllib.parse import urlsplit
from urllib.request import urlopen
from zipfile import BadZipFile, ZipFile

import shapefile


PVMBG_VECTORS = "https://vsi.esdm.go.id/portalmbg/api/download-asset/ga/krb/vector"
MAX_ARCHIVE = 64 * 1024 * 1024


def read_url(url: str) -> bytes:
    for attempt in range(2):
        try:
            with urlopen(url, timeout=30) as response:
                if urlsplit(response.url).hostname != urlsplit(url).hostname:
                    raise ValueError("Cross-host redirect when reading source data.")
                length = response.length
                if length is not None and length > MAX_ARCHIVE:
                    raise ValueError("Source data exceeds the archive limit.")
                data = response.read(length if length is not None else MAX_ARCHIVE + 1)
                if len(data) > MAX_ARCHIVE:
                    raise ValueError("Source data exceeds the archive limit.")
                if length is not None and len(data) != length:
                    raise ConnectionError("Source response was incomplete.")
                return data
        except (TimeoutError, ConnectionError, URLError) as error:
            if isinstance(error, HTTPError) or attempt == 1:
                raise


def load_zones(archive: bytes, code: str, name: str):
    features, levels, editions = [], set(), set()
    with ZipFile(io.BytesIO(archive)) as source:
        layers = [item for item in source.namelist() if item.lower().endswith(".shp")]
        if len(layers) != 1:
            raise ValueError("Select an archive with one KRB polygon layer.")
        paths = {p.casefold(): p for p in source.namelist()}
        stem = str(PurePosixPath(layers[0]).with_suffix(""))

        def file(suffix: str) -> bytes:
            path = paths.get((stem + suffix).casefold())
            if not path or source.getinfo(path).file_size > MAX_ARCHIVE:
                raise ValueError(f"Missing or oversized {suffix} component.")
            return source.read(path)

        projection = file(".prj").decode("ascii").upper()
        if not projection.lstrip().startswith("GEOGCS") or not re.search(r"WGS[_ ](?:19)?84", projection):
            raise ValueError("The source must be a longitude/latitude WGS 84 vector.")
        with shapefile.Reader(shp=io.BytesIO(file(".shp")), dbf=io.BytesIO(file(".dbf"))) as layer:
            bounds = list(layer.bbox)
            for item in layer.iterShapeRecords():
                attributes = {key.upper(): value for key, value in item.record.as_dict().items()}
                label = " ".join(str(attributes["NAMOBJ"]).casefold().split())
                label = re.sub(r"^(?:gunung api|gunung|g\.) ", "", label)
                if label not in {" ".join(name.casefold().split()), code.casefold()}:
                    raise ValueError("The zoning label does not match the selected MAGMA entry.")
                level = int(attributes["INDGA"])
                edition = int(attributes["THTERBIT"])
                geometry = item.shape.__geo_interface__
                if level not in (1, 2, 3) or geometry["type"] not in ("Polygon", "MultiPolygon"):
                    raise ValueError("The archive contains an unsupported zone or geometry.")
                levels.add(level)
                editions.add(edition)
                features.append({"type": "Feature", "geometry": geometry,
                                 "properties": {"namobj": name, "indga": level}})
    if not {2, 3}.issubset(levels) or len(editions) != 1 or min(editions) < 1900:
        raise ValueError("KRB II and III must be supplied in one identified edition.")
    return features, bounds, editions.pop()


def stage_region(item: dict, stage: Path):
    code, name = item["code"], item["name"]
    if not re.fullmatch(r"[A-Z0-9]{2,12}", code):
        raise ValueError("Invalid MAGMA code.")
    region_id = code.lower()
    lat, lng = float(item["latitude"]), float(item["longitude"])
    url = f"{PVMBG_VECTORS}/{code}"
    archive = read_url(url)
    features, (west, south, east, north), edition = load_zones(archive, code, name)
    # The margin extends the road pack beyond the zoning. It does not change the KRB polygons.
    bbox = [min(west, lng) - 0.10, min(south, lat) - 0.10,
            max(east, lng) + 0.10, max(north, lat) + 0.10]
    if not (94.5 <= bbox[0] < bbox[2] <= 141.5 and -11.5 <= bbox[1] < bbox[3] <= 6.5):
        raise ValueError("The pack bounds are outside supported Indonesian coverage.")
    rank = hashlib.sha256(archive).hexdigest()
    output = {
        "type": "FeatureCollection", "features": features, "source": url,
        "edition": edition, "archive_sha256": rank,
    }
    definition = {
        "region_id": region_id, "name": name, "volcano_code": code, "smithsonian_id": 0,
        "center_lat": lat, "center_lng": lng, "bbox": bbox,
        "version": f"krb-{edition}-{rank[:12]}", "pmtiles_bytes": 0,
        "graph_bytes": 0, "shelters_count": 0,
    }
    for suffix, payload in (("krb.geojson", output), ("region.json", definition)):
        target = stage / f"{region_id}.{suffix}"
        temp = target.with_suffix(target.suffix + ".tmp")
        temp.write_text(json.dumps(payload, ensure_ascii=False), encoding="utf-8")
        temp.replace(target)
    print(f"{name}: {len(features)} zona · KRB {edition} · {region_id}")


def bundle_catalog(staging_dir: Path, catalog_dir: Path, catalog: dict, imported_codes: list[str]):
    catalog_dir.mkdir(parents=True, exist_ok=True)
    for code in imported_codes:
        slug = code.lower()
        raw = (staging_dir / f"{slug}.krb.geojson").read_bytes()
        target = catalog_dir / f"{slug}.geojson"
        temporary = target.with_suffix(".tmp")
        temporary.write_bytes(raw)
        temporary.replace(target)

    entries = ["&["]
    for asset in sorted(catalog_dir.glob("*.geojson")):
        code = asset.stem.upper()
        if not re.fullmatch(r"[A-Z0-9]{2,12}", code) or code not in catalog:
            raise ValueError(f"Bundled file {asset.name} has no matching MAGMA volcano code.")
        raw = json.loads(asset.read_bytes())
        name = catalog[code]["name"]
        if raw["source"] != f"{PVMBG_VECTORS}/{code}" or any(
            feature["properties"]["namobj"].casefold() != name.casefold()
            for feature in raw["features"]
        ):
            raise ValueError(f"Bundled file {asset.name} does not match its MAGMA volcano.")
        entries.append(
            f"    ({json.dumps(code)}, {json.dumps(name, ensure_ascii=False)}, include_str!(\"{asset.name}\")),"
        )
    entries.append("]")
    index = catalog_dir / "index.rs"
    temporary = index.with_suffix(".tmp")
    temporary.write_text("\n".join(entries) + "\n", encoding="utf-8")
    temporary.replace(index)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--catalog-url", default="http://localhost:5173/bff/v1/volcanoes")
    parser.add_argument("--codes", nargs="+", required=True, help="MAGMA volcano codes or 'all'.")
    parser.add_argument("--staging-dir", type=Path, required=True)
    parser.add_argument("--catalog-dir", type=Path, help="Bundle verified KRB for the catalog map.")
    parser.add_argument("--approved-source", action="store_true",
                        help="Confirm organizer permission for the VSI endpoint and dataset use.")
    args = parser.parse_args()
    if not args.approved_source:
        parser.error("Confirm permission from the organizers before using --approved-source.")
    if args.staging_dir.resolve() == (Path(__file__).resolve().parents[1] / "backend/data/packs").resolve():
        parser.error("Use a staging directory separate from the default published pack directory.")
    catalog = {item["code"]: item for item in json.loads(read_url(args.catalog_url))["volcanoes"]}
    codes = sorted(catalog.keys() - {"MER", "SMR"}) if args.codes == ["all"] else list(dict.fromkeys(args.codes))
    args.staging_dir.mkdir(parents=True, exist_ok=True)
    def prepare(code: str) -> bool:
        try:
            if code not in catalog or code in {"MER", "SMR"}:
                raise ValueError("This code is absent from MAGMA or already has a built-in pack.")
            stage_region(catalog[code], args.staging_dir)
            return True
        except (OSError, TypeError, ValueError, KeyError, BadZipFile, shapefile.ShapefileException) as exc:
            print(f"{code}: {exc}")
            return False
    with ThreadPoolExecutor(max_workers=4) as pool:
        imported_codes = [code for code, success in zip(codes, pool.map(prepare, codes)) if success]
    if args.catalog_dir:
        bundle_catalog(args.staging_dir, args.catalog_dir, catalog, imported_codes)
    failures = len(codes) - len(imported_codes)
    print(f"Disiapkan: {len(codes) - failures}/{len(codes)}")
    raise SystemExit(1 if failures else 0)


if __name__ == "__main__":
    main()
