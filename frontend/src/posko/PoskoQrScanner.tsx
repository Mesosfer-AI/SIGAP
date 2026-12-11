import { useEffect, useRef, useState } from "react";
import { decodePoskoQrPixels, normalizePoskoQrToken, POSKO_QR_TOKEN_LIMIT } from "./qr";

const MAX_FRAME_SIDE = 960;
const MAX_IMAGE_BYTES = 8 * 1024 * 1024;
const QR_IMAGE_TYPES = "image/png,image/jpeg,image/webp,image/gif,image/svg+xml";
type ScanInput = "camera" | "image" | "paste";

function readQrFrame(
  canvas: HTMLCanvasElement,
  source: CanvasImageSource,
  width: number,
  height: number,
): string | null {
  if (!width || !height) return null;
  const scale = Math.min(1, MAX_FRAME_SIDE / Math.max(width, height));
  const frameWidth = Math.max(1, Math.round(width * scale));
  const frameHeight = Math.max(1, Math.round(height * scale));
  if (canvas.width !== frameWidth) canvas.width = frameWidth;
  if (canvas.height !== frameHeight) canvas.height = frameHeight;
  const context = canvas.getContext("2d", { willReadFrequently: true });
  if (!context) throw new Error("Browser tidak bisa membaca gambar QR.");

  context.fillStyle = "#fff";
  context.fillRect(0, 0, frameWidth, frameHeight);
  context.drawImage(source, 0, 0, frameWidth, frameHeight);
  return decodePoskoQrPixels(context.getImageData(0, 0, frameWidth, frameHeight));
}

async function scanCamera(video: HTMLVideoElement, signal: AbortSignal): Promise<string | null> {
  if (!navigator.mediaDevices?.getUserMedia) {
    throw new Error("Kamera tidak tersedia. Impor gambar QR atau tempel kode update.");
  }
  const stream = await navigator.mediaDevices.getUserMedia({
    video: { facingMode: { ideal: "environment" }, width: { ideal: 960 } },
    audio: false,
  }).catch(() => {
    throw new Error("Kamera tidak bisa dibuka. Periksa izin kamera atau impor gambar QR.");
  });
  const release = () => {
    for (const track of stream.getTracks()) track.stop();
    if (video.srcObject === stream) video.srcObject = null;
  };
  signal.addEventListener("abort", release, { once: true });
  try {
    if (signal.aborted) return null;
    video.srcObject = stream;
    const canvas = document.createElement("canvas");
    const deadline = performance.now() + 30_000;
    while (!signal.aborted && performance.now() < deadline) {
      if (video.readyState >= 2) {
        const token = readQrFrame(canvas, video, video.videoWidth, video.videoHeight);
        if (token) return token;
      }
      await new Promise<void>((resolve) => window.setTimeout(resolve, 150));
    }
    return null;
  } finally {
    signal.removeEventListener("abort", release);
    release();
  }
}

async function scanImage(file: File, signal: AbortSignal): Promise<string | null> {
  if (file.size > MAX_IMAGE_BYTES) throw new Error("Ukuran gambar QR melebihi 8 MB.");
  const imageUrl = URL.createObjectURL(file);
  try {
    const image = new Image();
    image.src = imageUrl;
    await image.decode().catch(() => { throw new Error("Gambar QR tidak bisa dibuka."); });
    if (signal.aborted) return null;
    return readQrFrame(document.createElement("canvas"), image, image.naturalWidth, image.naturalHeight);
  } finally {
    URL.revokeObjectURL(imageUrl);
  }
}

export function PoskoQrScanner({ onMessage }: { onMessage: (message: string) => Promise<string> }) {
  const video = useRef<HTMLVideoElement>(null);
  const operation = useRef<AbortController | null>(null);
  const [mode, setMode] = useState<ScanInput | "verifying" | null>(null);
  const [status, setStatus] = useState("");
  const [pasted, setPasted] = useState("");

  useEffect(() => () => operation.current?.abort(), []);

  async function receive(
    nextMode: ScanInput,
    read: (signal: AbortSignal) => Promise<string | null> | string | null,
  ) {
    if (operation.current) return;
    const current = new AbortController();
    operation.current = current;
    setMode(nextMode);
    setStatus("");
    try {
      const token = await read(current.signal);
      if (current.signal.aborted) return;
      if (!token) {
        setStatus(nextMode === "paste"
          ? "Kode update posko tidak valid."
          : "QR update posko belum terbaca. Coba lagi atau tempel kode update.");
        return;
      }
      setMode("verifying");
      const result = await onMessage(token);
      if (current.signal.aborted) return;
      setStatus(result);
      if (nextMode === "paste") setPasted("");
    } catch (error) {
      if (!current.signal.aborted) {
        setStatus(error instanceof Error ? error.message : "Update posko belum bisa diimpor.");
      }
    } finally {
      if (operation.current === current && !current.signal.aborted) {
        operation.current = null;
        setMode(null);
      }
    }
  }

  function stopCamera() {
    operation.current?.abort();
    operation.current = null;
    setMode(null);
  }

  const buttonStyle = "min-h-11 rounded-md border border-current px-3 py-2 text-sm font-semibold disabled:opacity-50";
  return (
    <div className="grid gap-3">
      <div className="flex flex-wrap gap-2">
        {mode === "camera" ? (
          <button type="button" className={buttonStyle} onClick={stopCamera}>Hentikan kamera</button>
        ) : (
          <button
            type="button"
            className={buttonStyle}
            disabled={mode !== null}
            onClick={() => {
              const preview = video.current;
              if (preview) void receive("camera", (signal) => scanCamera(preview, signal));
            }}
          >
            Pindai QR
          </button>
        )}
        <label className={`${buttonStyle} relative inline-flex items-center focus-within:outline focus-within:outline-offset-2 ${mode ? "opacity-50" : "cursor-pointer"}`}>
          Impor gambar QR
          <input
            className="absolute inset-0 size-full cursor-pointer opacity-0"
            type="file"
            accept={QR_IMAGE_TYPES}
            disabled={mode !== null}
            onChange={(event) => {
              const file = event.currentTarget.files?.[0];
              event.currentTarget.value = "";
              if (file) void receive("image", (signal) => scanImage(file, signal));
            }}
          />
        </label>
      </div>
      <video
        ref={video}
        hidden={mode !== "camera"}
        autoPlay
        muted
        playsInline
        aria-label="Pratinjau kamera pemindai QR"
        className="max-h-60 w-full rounded-md object-contain"
      />
      <form
        className="grid gap-2"
        onSubmit={(event) => {
          event.preventDefault();
          void receive("paste", () => normalizePoskoQrToken(pasted));
        }}
      >
        <label className="grid gap-1 text-sm">
          Kode update posko
          <input
            className="rounded-md border border-current bg-transparent px-3 py-2 font-mono text-sm"
            type="text"
            autoComplete="off"
            autoCapitalize="off"
            spellCheck={false}
            maxLength={POSKO_QR_TOKEN_LIMIT + 16}
            placeholder="s1.…"
            value={pasted}
            onChange={(event) => setPasted(event.currentTarget.value)}
          />
        </label>
        <button type="submit" className={`${buttonStyle} justify-self-start`} disabled={mode !== null || !pasted.trim()}>
          Impor kode
        </button>
      </form>
      <p role="status" className="text-sm" hidden={!status}>{status}</p>
    </div>
  );
}
