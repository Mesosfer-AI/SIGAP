import { expect, test } from "bun:test";
import encodeQR from "qr";
import { decodePoskoQrPixels, normalizePoskoQrToken } from "../posko/qr";

const updateToken = `s1.WyJtZXJhcGkiLCJ2MSIsImVkZ2UtNyIsMSwxMDAwLDIwMDAsMV0.${"A".repeat(86)}`;

function qrPixels(message: string) {
  const matrix = encodeQR(message, "raw", { border: 4, scale: 5 });
  const data = new Uint8ClampedArray(matrix.length * matrix.length * 4);
  for (const [y, row] of matrix.entries()) {
    for (const [x, dark] of row.entries()) {
      const offset = (y * matrix.length + x) * 4;
      data.fill(dark ? 0 : 255, offset, offset + 3);
      data[offset + 3] = 255;
    }
  }
  return { data, width: matrix.length, height: matrix.length };
}

test("extracts the signed update intact from offline QR pixels", () => {
  expect(decodePoskoQrPixels(qrPixels(updateToken))).toBe(updateToken);
});

test("never forwards a URL or unrelated QR content to the update verifier", () => {
  expect(decodePoskoQrPixels(qrPixels(`https://example.com/${updateToken}`))).toBeNull();
});

test("pasted tokens tolerate outer whitespace but reject incomplete signatures", () => {
  expect(normalizePoskoQrToken(`\n ${updateToken}\r\n`)).toBe(updateToken);
  expect(normalizePoskoQrToken(updateToken.slice(0, -1))).toBeNull();
});
