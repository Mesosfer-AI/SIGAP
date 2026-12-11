import { readFile, writeFile } from "node:fs/promises";
import encodeQR from "qr";
import { normalizePoskoQrToken } from "../src/posko/qr.ts";

const [source, destination, ...extra] = process.argv.slice(2);
try {
  if (!source || extra.length > 0) {
    throw new Error("Usage: bun run posko:qr <token-file> [output.svg]");
  }
  const file = await readFile(source, "utf8");
  const token = normalizePoskoQrToken(file);
  if (!token) throw new Error("The file must contain a single signed posko update token.");

  const svg = `${encodeQR(token, "svg", { ecc: "medium", border: 4, scale: 8 })}\n`;
  if (destination) {
    await writeFile(destination, svg, { encoding: "utf8", flag: "wx" });
  } else {
    process.stdout.write(svg);
  }
} catch (error) {
  console.error(error instanceof Error ? error.message : error);
  process.exitCode = 1;
}
