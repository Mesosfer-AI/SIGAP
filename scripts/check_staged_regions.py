"""Build and check all prepared KRB regions locally; this command never publishes packs."""

import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor, as_completed
import json
from pathlib import Path
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[1]


def run(command, timeout):
    return subprocess.run(command, cwd=ROOT, encoding="utf-8", errors="replace",
                          stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=timeout)


def check_region(stage, region, samples, timeout):
    result = {"region_id": region, "graph": "failed", "validation": "pending"}
    try:
        if not (stage / f"{region}.graph.json").is_file():
            build = run([sys.executable, "scripts/build_region_packs.py", "--definitions", str(stage),
                         "--output-dir", str(stage), "--regions", region, "--skip-pmtiles"], timeout)
            if build.returncode:
                result["message"] = build.stdout[-2500:]
                return result
        result["graph"] = "available"
        check = run(["bun", "frontend/scripts/check-zone-exits.ts", str(stage), region, str(samples)], 150)
        try:
            result["route_sample"] = json.loads(check.stdout.strip().splitlines()[-1])
        except (ValueError, IndexError):
            result["validation"] = "failed"
            result["message"] = check.stdout[-2500:]
            return result
        sampled = result["route_sample"]
        if not sampled["checked"]:
            result["validation"] = "no_origins"
        elif not sampled["withRoute"]:
            result["validation"] = "no_exit"
        elif sampled["withoutRoute"]:
            result["validation"] = "partial_exit"
        else:
            result["validation"] = "all_sampled_exits"
    except subprocess.TimeoutExpired:
        result["validation"] = "timed_out" if result["graph"] == "available" else "pending"
        result["message"] = "The external graph build or route validation exceeded the time limit."
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stage", type=Path)
    parser.add_argument("--jobs", type=int, choices=range(1, 7), default=3)
    parser.add_argument("--samples", type=int, default=60)
    parser.add_argument("--build-timeout", type=int, default=150)
    parser.add_argument("--regions", nargs="+", help="Optional subset of staged region IDs.")
    args = parser.parse_args()
    stage = args.stage.resolve()
    if stage == (ROOT / "backend/data/packs").resolve():
        parser.error("Use a staging directory separate from the published pack directory.")
    available = {path.name.removesuffix(".region.json") for path in stage.glob("*.region.json")}
    regions = sorted(set(args.regions) if args.regions else available)
    if not regions or set(regions) - available or min(args.samples, args.build_timeout) < 1:
        parser.error("Select existing staging definitions and positive limits.")
    report_path = stage / "route-validation.json"
    results = json.loads(report_path.read_text(encoding="utf-8")) if report_path.exists() else {}
    pending = [region for region in regions if args.regions or
               results.get(region, {}).get("validation") not in {
                   "no_origins", "no_exit", "partial_exit", "all_sampled_exits"
               }]
    print(f"Checking {len(pending)}/{len(regions)} staged regions.", flush=True)
    with ThreadPoolExecutor(max_workers=args.jobs) as pool:
        work = {pool.submit(check_region, stage, region, args.samples, args.build_timeout): region
                for region in pending}
        for future in as_completed(work):
            result = future.result()
            results[work[future]] = result
            temporary = report_path.with_suffix(".json.tmp")
            temporary.write_text(json.dumps(results, indent=2, ensure_ascii=False), encoding="utf-8")
            temporary.replace(report_path)
            print(json.dumps(result, ensure_ascii=False)[:450], flush=True)
    print(json.dumps(Counter(results[region]["validation"] for region in regions)), flush=True)


if __name__ == "__main__":
    main()
