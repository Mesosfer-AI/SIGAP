# PVMBG volcanic hazard zoning

These WGS 84 polygons come from the PVMBG [Portal Mitigasi Bencana Geologi](https://vsi.esdm.go.id/portalmbg/) vector downloads. `edition` comes from the shapefile's `THTERBIT` attribute. The conversion preserves all coordinates and holes, changing ring orientation to GeoJSON convention.

| Region | Edition | Source archive | Archive SHA-256 |
| --- | --- | --- | --- |
| Merapi | 2010 | [MER](https://vsi.esdm.go.id/portalmbg/api/download-asset/ga/krb/vector/MER) | `9d7e3c3ba79c19b73a9abe09a5125f7580a7e002ae61aff82c785265a225d65f` |
| Semeru | 2021 | [SMR](https://vsi.esdm.go.id/portalmbg/api/download-asset/ga/krb/vector/SMR) | `886bfc3ff12a58294421436e859f164f2e6310fe0c35dbf896b07f435fa100bc` |

PVMBG [announced the updated Semeru map](https://geologi.esdm.go.id/media-center/badan-geologi-terbitkan-pemutakhiran-peta-kawasan-rawan-bencana-gunung-api-semeru) in January 2022. The downloadable vector archive names its layer `KRB_SEMERU_2021` and includes metadata with a 2023 publication date.

Region pack manifests distribute the zoning with edition and source. For a newer PVMBG export, a server operator can add `<region>.krb.geojson` to `REGION_PACK_DIR` using the same FeatureCollection shape, WGS 84 coordinates, `source` URL, `edition`, and `namobj` and `indga` properties. The server falls back to the bundled edition if the file is missing, older, or invalid. Download the updated region pack to refresh a device that already has a cached edition.

The catalog map also uses PVMBG vectors in `catalog/`. These are dated editions with their own source URL and archive SHA-256. MAGMA activity recommendations are served separately from the current VAR feed. To refresh the catalog bundle using the running BFF and the existing PyShp environment, run this from the workspace root.

```sh
python scripts/import_pvmbg_krb.py --codes all --staging-dir backend/target/catalog-krb-staging --catalog-dir backend/src/hazard/krb_data/catalog
```

The importer logs codes with unavailable or unsupported vectors and preserves their previously verified editions. Rebuild the BFF to serve the updated bundle.
