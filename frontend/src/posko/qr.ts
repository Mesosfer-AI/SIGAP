import decodeQR, { type Image } from "qr/decode.js";

export const POSKO_QR_TOKEN_LIMIT = 220;

export function normalizePoskoQrToken(raw: string): string | null {
  const token = raw.trim();
  if (token.length > POSKO_QR_TOKEN_LIMIT) return null;
  return /^s1\.[a-zA-Z0-9_-]+\.[a-zA-Z0-9_-]{86}$/.test(token) ? token : null;
}

export function decodePoskoQrPixels(pixels: Image): string | null {
  try {
    return normalizePoskoQrToken(decodeQR(pixels, { effort: 3, timeLimit: 20 }));
  } catch {
    return null;
  }
}
